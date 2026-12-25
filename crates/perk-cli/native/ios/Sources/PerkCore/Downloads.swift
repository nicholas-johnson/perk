import Foundation

enum DownloadError: Error { case invalid, expired, busy }

struct DownloadChunk: Sendable {
    let bytes: Data
    let response: HTTPURLResponse

    static func fetch(_ request: URLRequest, limit: Int) async throws -> Self {
        let config = URLSessionConfiguration.ephemeral
        config.httpCookieStorage = nil
        config.urlCredentialStorage = nil
        config.urlCache = nil
        let session = URLSession(configuration: config)
        defer { session.invalidateAndCancel() }
        let (stream, reply) = try await session.bytes(for: request, delegate: URLSessionTransport.NoRedirect())
        guard let http = reply as? HTTPURLResponse else { throw DownloadError.invalid }
        guard http.statusCode == 200 || http.statusCode == 206 else {
            return Self(bytes: Data(), response: http)
        }
        let cap = http.statusCode == 206 ? min(limit, 1_048_576) : limit
        guard (1...cap).contains(Int(http.expectedContentLength)) else { throw DownloadError.invalid }
        var data = Data()
        for try await byte in stream {
            guard data.count < cap else { throw DownloadError.invalid }
            if data.count.isMultiple(of: 65536) { try Task.checkCancellation() }
            data.append(byte)
        }
        return Self(bytes: data, response: http)
    }
}

/// Only a verified range is durable. A torn write can only leave a shorter
/// prefix, whose actual length is used for the next request.
@MainActor
public final class DownloadStore {
    private struct Record: Codable {
        var tag: String
        var total: Int
    }
    private struct File {
        let data: URL
        let metadata: URL
        var count: Int { (try? FileManager.default.attributesOfItem(atPath: data.path)[.size] as? NSNumber)?.intValue ?? 0 }
        func record(limit: Int) -> Record? {
            guard let bytes = try? Data(contentsOf: metadata),
                  let record = try? JSONDecoder().decode(Record.self, from: bytes),
                  record.total > 0, record.total <= limit, count > 0, count <= record.total else { return nil }
            return record
        }
        func clear() throws {
            for url in [metadata, data] where FileManager.default.fileExists(atPath: url.path) {
                try FileManager.default.removeItem(at: url)
            }
        }
    }
    private weak var client: Client?
    private let root: URL
    private let fetch: (URLRequest, Int) async throws -> DownloadChunk
    private var owner: String?
    private var active = Set<URL>()

    init(client: Client, root: URL = URL.applicationSupportDirectory.appending(path: "PerkDownloads"),
         fetch: @escaping (URLRequest, Int) async throws -> DownloadChunk = DownloadChunk.fetch) {
        self.client = client
        self.root = root.appending(path: PreferenceKey.digest(client.server))
        self.fetch = fetch
        identityChanged()
    }

    func identityChanged() {
        owner = client?.sessionIdentity
        let manager = FileManager.default
        guard let names = try? manager.contentsOfDirectory(atPath: root.path) else { return }
        for name in names where name != owner {
            try? manager.removeItem(at: root.appending(path: name))
        }
    }

    private func locate(_ src: String) throws -> File {
        if owner != client?.sessionIdentity { identityChanged() }
        guard let owner, client?.validAction(src) == true, !src.contains("?"), !src.contains("%"),
              !src.split(separator:"/").contains(where: {$0=="." || $0==".."}) else { throw DownloadError.expired }
        let file = root.appending(path: owner).appending(path: PreferenceKey.digest(src))
        return File(data: file, metadata: file.appendingPathExtension("json"))
    }

    public func status(_ src: String, limit: Int) -> String {
        guard let file = try? locate(src), let record = file.record(limit: limit) else { return "idle" }
        return file.count == record.total ? "ready" : "paused"
    }

    public func remove(_ src: String) throws {
        let file = try locate(src)
        guard !active.contains(file.data) else { throw DownloadError.busy }
        try file.clear()
    }

    public func imageData(_ src: String, limit: Int) throws -> Data? {
        let file = try locate(src)
        guard let record = file.record(limit:limit), file.count==record.total, record.total<=16777216 else {return nil}
        return try Data(contentsOf:file.data, options:.mappedIfSafe)
    }

    public func preview(_ src: String, limit: Int) throws -> String {
        let file = try locate(src)
        guard let record = file.record(limit: limit), file.count == record.total else { throw DownloadError.invalid }
        let handle = try FileHandle(forReadingFrom: file.data)
        defer { try? handle.close() }
        let cap = 1_048_576
        guard let bytes = try handle.read(upToCount: cap) else { throw DownloadError.invalid }
        if record.total > cap { return String(decoding: bytes, as: UTF8.self) + "…" }
        guard let text = String(data: bytes, encoding: .utf8) else { throw DownloadError.invalid }
        return text
    }

    public func download(_ src: String, limit: Int, progress: (Double) -> Void) async throws {
        let file = try locate(src)
        guard let client, let identity = owner, let url = URL(string: client.server + src), (1...268_435_456).contains(limit) else { throw DownloadError.invalid }
        guard active.insert(file.data).inserted else { throw DownloadError.busy }
        defer { active.remove(file.data) }
        var directory = file.data.deletingLastPathComponent()
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try directory.setResourceValues(values)
        var record = file.record(limit: limit)
        if record == nil { try file.clear() }
        var restarted = false
        while true {
            try Task.checkCancellation()
            let epoch = client.generation
            guard client.sessionIdentity == identity else { throw DownloadError.expired }
            let start = file.count
            if start == record?.total { progress(1); return }
            let end = min(record?.total ?? limit, start + 1_048_576) - 1
            var request = URLRequest(url: url)
            request.allHTTPHeaderFields = client.headers()
            request.setValue("text/plain, application/octet-stream", forHTTPHeaderField: "Accept")
            request.setValue("identity", forHTTPHeaderField: "Accept-Encoding")
            request.setValue("bytes=\(start)-\(end)", forHTTPHeaderField: "Range")
            request.setValue(record?.tag, forHTTPHeaderField: "If-Range")
            let chunk = try await fetch(request, limit)
            try Task.checkCancellation()
            guard client.generation == epoch, client.sessionIdentity == identity, owner == identity else { throw DownloadError.expired }
            let response = chunk.response
            if response.statusCode == 426 {
                throw Failure.updateRequired("Update this app to download content.")
            }
            if response.statusCode == 401 {
                client.tokens.token = nil
                identityChanged()
                throw Failure.unauthorized
            }
            if [403,404].contains(response.statusCode) {
                try file.clear()
                throw DownloadError.expired
            }
            func header(_ key: String) -> String { response.value(forHTTPHeaderField: key) ?? "" }
            if response.statusCode == 416 && start > 0 && !restarted {
                restarted = true
                try file.clear()
                record = nil
                continue
            }
            let tag = header("ETag")
            let mime = header("Content-Type").lowercased().replacingOccurrences(of: " ", with: "")
            guard ["text/plain","text/plain;charset=utf-8","application/octet-stream"].contains(mime),
                  ["", "identity"].contains(header("Content-Encoding").lowercased()),
                  Int(header("Content-Length")) == chunk.bytes.count,
                  !chunk.bytes.isEmpty, chunk.bytes.count <= limit,
                  tag.wholeMatch(of: #/"[!#-~]*"/#) != nil else { throw DownloadError.invalid }
            let total: Int
            if response.statusCode == 200 {
                guard header("Content-Range").isEmpty else { throw DownloadError.invalid }
                total = chunk.bytes.count
                try file.clear()
            } else {
                guard response.statusCode == 206,
                      let range = header("Content-Range").wholeMatch(of: #/bytes ([0-9]+)-([0-9]+)\/([0-9]+)/#),
                      Int(range.1) == start, let last = Int(range.2), last <= end,
                      last == start + chunk.bytes.count - 1, let length = Int(range.3),
                      last < length, length <= limit else { throw DownloadError.invalid }
                if let record, record.tag != tag || record.total != length {
                    try file.clear()
                    throw DownloadError.invalid
                }
                total = length
            }
            if start == 0 || response.statusCode == 200 {
                let next = Record(tag: tag, total: total)
                try JSONEncoder().encode(next).write(to: file.metadata, options: [.atomic, .completeFileProtection])
                try chunk.bytes.write(to: file.data, options: [.atomic, .completeFileProtection])
                record = next
            } else {
                let handle = try FileHandle(forWritingTo: file.data)
                defer { try? handle.close() }
                guard try handle.seekToEnd() == start else { throw DownloadError.invalid }
                try handle.write(contentsOf: chunk.bytes)
            }
            progress(Double(file.count) / Double(total))
            if file.count == total { return }
        }
    }
}
