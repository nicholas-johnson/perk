import Foundation
import XCTest
@testable import PerkCore

@MainActor
final class DownloadTests: XCTestCase {
    private let root = URL.temporaryDirectory.appending(path: UUID().uuidString)
    private let path = "/guide.txt"
    private let tokens = MemoryTokenStore(token: "secret")
    private lazy var client = Client(server: "https://example.test", version: "1.0", tokens: tokens)

    private func chunk(_ req: URLRequest, status: Int = 206, range: String = "bytes 0-2/6",
                       tag: String = "\"v1\"", content: String = "abc") -> DownloadChunk {
        let bytes = Data(content.utf8)
        var headers = ["ETag": tag, "Content-Type": "text/plain; charset=utf-8", "Content-Length": String(bytes.count)]
        if status == 206 { headers["Content-Range"] = range }
        let reply = HTTPURLResponse(url: req.url!, statusCode: status, httpVersion: "HTTP/1.1", headerFields: headers)!
        return DownloadChunk(bytes: bytes, response: reply)
    }

    func testRestartAndIdentityIsolation() async throws {
        defer { try? FileManager.default.removeItem(at: root) }
        let first = DownloadStore(client: client, root: root) { [self] req, _ in
            XCTAssertEqual(req.value(forHTTPHeaderField: "Authorization"), "Bearer secret")
            XCTAssertEqual(req.value(forHTTPHeaderField: "Perk-Client"), "native")
            XCTAssertEqual(req.value(forHTTPHeaderField: "Perk-App-Version"), "1.0")
            if req.value(forHTTPHeaderField: "Range") != "bytes=0-9" { throw URLError(.networkConnectionLost) }
            return chunk(req)
        }
        do {
            try await first.download(path, limit: 10) { XCTAssertEqual($0, 0.5) }
            XCTFail("network failure expected")
        } catch is URLError {}
        XCTAssertEqual(first.status(path, limit: 10), "paused")
        XCTAssertThrowsError(try first.preview(path, limit: 10))
        let second = DownloadStore(client: client, root: root) { [self] req, _ in
            XCTAssertEqual(req.value(forHTTPHeaderField: "Range"), "bytes=3-5")
            XCTAssertEqual(req.value(forHTTPHeaderField: "If-Range"), "\"v1\"")
            return chunk(req, range: "bytes 3-5/6", content: "def")
        }
        try await second.download(path, limit: 10) { XCTAssertEqual($0, 1) }
        XCTAssertEqual(try second.preview(path, limit: 10), "abcdef")
        XCTAssertThrowsError(try second.preview(path, limit: 4))
        tokens.token = "other"
        XCTAssertThrowsError(try second.preview(path, limit: 10))
        tokens.token = "secret"
        XCTAssertEqual(first.status(path, limit: 10), "idle")
    }

    func testNoLateWritesAcrossSignOutOrCancellation() async throws {
        defer { try? FileManager.default.removeItem(at: root) }
        for cancel in [false, true] {
            tokens.token = "secret"
            let store = DownloadStore(client: client, root: root) { [self] req, _ in
                if cancel { withUnsafeCurrentTask { $0?.cancel() } }
                else { tokens.token = nil }
                return chunk(req, status: 200)
            }
            let work = Task { try await store.download(path, limit: 10) { _ in XCTFail() } }
            do { try await work.value; XCTFail("stale download") } catch {}
            tokens.token = "secret"
            XCTAssertThrowsError(try store.preview(path, limit: 10))
        }
    }

    func testRejectsBrokenRangeWeakTagWrongOriginAndOversizedReply() async throws {
        defer { try? FileManager.default.removeItem(at: root) }
        for (tag, range) in [("W/\"v1\"", "bytes 0-2/6"), ("\"v1\"", "bytes 1-3/6"),
                             ("\"v1\"", "bytes 0-4/6"), ("\"v1\"", "bytes 0-2/11")] {
            let store = DownloadStore(client: client, root: root) { [self] req, _ in
                XCTAssertEqual(req.url?.host, "example.test")
                return chunk(req, range: range, tag: tag)
            }
            for source in [path, "//other.test/private"] {
                do { try await store.download(source, limit: 10) { _ in XCTFail() }; XCTFail() } catch {}
                XCTAssertThrowsError(try store.preview(source, limit: 10))
            }
        }
    }

    func testFullReplacementAfterETagChangeAndDelete() async throws {
        defer { try? FileManager.default.removeItem(at: root) }
        let store = DownloadStore(client: client, root: root) { [self] req, _ in
            if req.value(forHTTPHeaderField: "If-Range") != nil {
                return chunk(req, status: 200, tag: "\"v2\"", content: "new")
            }
            return chunk(req)
        }
        try await store.download(path, limit: 10) { _ in }
        XCTAssertEqual(try store.preview(path, limit: 10), "new")
        try store.remove(path)
        XCTAssertEqual(store.status(path, limit: 10), "idle")
    }
}
