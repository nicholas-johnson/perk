import Foundation

/// Where the session token is kept between launches. On a phone this is the
/// Keychain.
public protocol TokenStore: AnyObject {
    var token: String? { get set }
}

/// A token that lasts as long as the process. Tests use it.
public final class MemoryTokenStore: TokenStore {
    public var token: String?

    public init(token: String? = nil) {
        self.token = token
    }
}

public struct HTTPRequest: Sendable {
    public var method: String
    public var url: String
    public var headers: [String: String]
    public var body: Data?
}

public struct HTTPResponse: Sendable {
    public var status: Int
    public var body: Data

    public init(status: Int, body: Data) {
        self.status = status
        self.body = body
    }
}

/// Sends one request. The app uses `URLSession`; tests answer from memory.
public protocol Transport: Sendable {
    func send(_ request: HTTPRequest) async throws -> HTTPResponse
}

/// `URLSession`, without cookies. The session is the bearer token and
/// nothing else, so two requests can never disagree about who is signed in.
public struct URLSessionTransport: Transport {
    final class NoRedirect: NSObject, URLSessionTaskDelegate {
        func urlSession(_ session: URLSession, task: URLSessionTask,
                        willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
                        completionHandler: @escaping @Sendable (URLRequest?) -> Void) {
            completionHandler(nil)
        }
    }

    private let session: URLSession

    public init() {
        let config = URLSessionConfiguration.ephemeral
        config.httpCookieStorage = nil
        config.httpShouldSetCookies = false
        config.httpCookieAcceptPolicy = .never
        config.requestCachePolicy = .reloadIgnoringLocalCacheData
        config.timeoutIntervalForRequest = 30
        session = URLSession(configuration: config)
    }

    public func send(_ request: HTTPRequest) async throws -> HTTPResponse {
        guard let url = URL(string: request.url) else {
            throw URLError(.badURL)
        }
        var r = URLRequest(url: url)
        r.httpMethod = request.method
        r.httpBody = request.body
        for (name, value) in request.headers {
            r.setValue(value, forHTTPHeaderField: name)
        }
        // Redirects for Perk actions are explicit JSON results. The transport
        // never forwards credentials, installation IDs or POST bodies.
        let protected = request.method == "POST" || r.value(forHTTPHeaderField: "Authorization") != nil
            || r.value(forHTTPHeaderField: "Perk-Installation") != nil
        let (data, response) = try await session.data(for: r, delegate: protected ? NoRedirect() : nil)
        return HTTPResponse(status: (response as? HTTPURLResponse)?.statusCode ?? 0, body: data)
    }
}

/// Why a request did not give the app what it asked for.
public enum Failure: Error, Equatable, Sendable {
    /// `401`: nobody is signed in, or the session ended. The app opens the
    /// login screen.
    case unauthorized
    /// `404`: the server has nothing at this path.
    case notFound
    /// `426`: this build is older than the server's `[native] min_version`.
    case updateRequired(String)
    /// Anything else, with text that is safe to show.
    case message(String)
}

/// What a successful post answers with.
public struct PostResult: Equatable, Sendable {
    /// Where to go next, as an `href`.
    public let redirect: String?
}

/// Talks to the Perk server: a screen's data, and its actions.
public final class Client {
    /// `https://example.com`, with no trailing slash.
    public let server: String
    /// The app's version, sent as `Perk-App-Version`.
    public let version: String
    public let tokens: TokenStore

    public var sessionIdentity: String? {
        guard let token = tokens.token, !token.isEmpty else { return nil }
        return PreferenceKey.digest([server, linkHost ?? "", token].map { "\($0.utf8.count):" + $0 }.joined())
    }

    @MainActor public lazy var downloads = DownloadStore(client: self)

    private let transport: Transport
    private var installation: UUID?
    // Routing hint only. The transport origin always remains the configured server.
    var linkHost: String?

    convenience init(config: AppConfig, tokens: TokenStore, transport: Transport) {
        self.init(server: config.server, version: config.version, tokens: tokens, transport: transport)
        installation = config.installation
    }

    public init(server: String, version: String, tokens: TokenStore, transport: Transport = URLSessionTransport()) {
        var server = server
        while server.hasSuffix("/") { server.removeLast() }
        self.server = server
        self.version = version
        self.tokens = tokens
        self.transport = transport
    }

    /// A path on the server as a full URL. A URL that is already full is
    /// returned as it is, and `//host/path` gets `https:`.
    public func url(_ href: String) -> String {
        if href.hasPrefix("//") { return "https:" + href }
        if href.hasPrefix("/") { return server + href }
        return href
    }

    func validAction(_ action: String) -> Bool {
        guard action.hasPrefix("/"), !action.hasPrefix("//"), !action.contains("\\"),
              !action.utf8.contains(where: { $0 <= 32 || $0 == 127 }),
              let parts = URLComponents(string: action, encodingInvalidCharacters: false),
              parts.host == nil, parts.scheme == nil, parts.fragment == nil,
              !parts.path.hasPrefix("//"), !parts.path.contains("\\"),
              !parts.path.utf8.contains(where: { $0 < 32 || $0 == 127 }) else { return false }
        return true
    }

    func headers() -> [String: String] {
        var h = ["Perk-Client": "native", "Perk-App-Version": version, "Accept": "application/json"]
        if let linkHost { h["Perk-Link-Host"] = linkHost }
        if let installation { h["Perk-Installation"] = installation.uuidString.lowercased() }
        if let token = tokens.token, !token.isEmpty {
            h["Authorization"] = "Bearer " + token
        }
        return h
    }

    @MainActor
    private func send(_ request: HTTPRequest) async -> Result<JSON, Failure> {
        let response: HTTPResponse
        do {
            response = try await transport.send(request)
        } catch {
            return .failure(.message("The server could not be reached. Check your connection and try again."))
        }
        guard !Task.isCancelled, request.headers["Perk-Link-Host"] == linkHost, request.headers["Authorization"] == headers()["Authorization"] else {
            return .failure(.message("This request belongs to a previous session."))
        }
        let body = try? JSON.parse(response.body)
        if (200..<300).contains(response.status) {
            guard let body else {
                return .failure(.message("The server sent an answer this app could not read."))
            }
            return .success(body)
        }
        let said = body?["error"]?.string
        switch response.status {
        case 401:
            // The token, if there was one, no longer names a session.
            tokens.token = nil
            downloads.identityChanged()
            return .failure(.unauthorized)
        case 404:
            return .failure(.notFound)
        case 426:
            return .failure(.updateRequired(said ?? "This version of the app is no longer supported. Update it to continue."))
        default:
            // A form that failed validation lists a message for each field.
            if let errors = body?["errors"]?.object, !errors.isEmpty {
                let lines = errors.keys.sorted().compactMap { errors[$0]?.string }
                return .failure(.message(lines.joined(separator: "\n")))
            }
            return .failure(.message(said ?? "The server answered with an error (\(response.status))."))
        }
    }

    /// Loads a screen's data: every `load="server"` source, or the one
    /// source named. The answer maps each source's name to its value.
    @MainActor
    public func data(path: String, query: [Field], source: SourceRequest? = nil) async -> Result<[String: JSON], Failure> {
        let relative = Routes.dataURL(path: path, query: query, source: source.map { ($0.name, $0.args) })
        guard relative.hasPrefix("/"), !relative.hasPrefix("//") else {
            return .failure(.message("Invalid data destination."))
        }
        let result = await send(HTTPRequest(method: "GET", url: server + relative, headers: headers(), body: nil))
        return result.map { $0["s"]?.object ?? [:] }
    }

    @MainActor
    func notify(action: String, fields: [Field]) async {
        guard validAction(action) else { return }
        var h = headers()
        h["Content-Type"] = "application/x-www-form-urlencoded"
        h["perk-notification"] = "1"
        let request = HTTPRequest(method: "POST", url: server + action, headers: h, body: Data(Routes.formEncode(fields).utf8))
        _ = try? await transport.send(request)
    }

    enum SaveResult { case success, transient, failed }

    /// A preference cannot change session state or follow an action redirect.
    @MainActor
    func savePreference(action: String, fields: [Field]) async -> SaveResult {
        guard validAction(action) else { return .failed }
        var h = headers()
        h["Content-Type"] = "application/x-www-form-urlencoded"
        h["perk-save"] = "1"
        let request = HTTPRequest(method: "POST", url: server + action, headers: h, body: Data(Routes.formEncode(fields).utf8))
        do {
            let response = try await transport.send(request)
            if response.status >= 500 || [408, 429].contains(response.status) { return .transient }
            guard (200..<300).contains(response.status),
                  let answer = try? JSON.parse(response.body), answer["type"]?.string == "success",
                  answer["redirect"] == nil, answer["token"] == nil else { return .failed }
            return .success
        } catch {
            return .transient
        }
    }

    /// Bind the verification request to the session that started the store sheet.
    public func purchaseVerifier(action: String, product: String, restore: Bool) -> ((String) async -> Bool)? {
        guard server.hasPrefix("https://"), validAction(action), !product.isEmpty else { return nil }
        var h = headers()
        guard h["Authorization"] != nil else { return nil }
        h["Content-Type"] = "application/json"
        return { evidence in
            guard !Task.isCancelled, !evidence.isEmpty,
                  h["Perk-Link-Host"] == self.linkHost, h["Authorization"] == self.headers()["Authorization"],
                  let body = try? JSONEncoder().encode(["store": "apple", "product": product,
                      "operation": restore ? "restore" : "purchase", "evidence": evidence]) else { return false }
            let request = HTTPRequest(method: "POST", url: self.server + action, headers: h, body: body)
            guard case .success(let result) = await self.send(request) else { return false }
            return result["granted"]?.bool == true && result["token"] == nil && result["redirect"] == nil
        }
    }

    /// Posts a `<Button action>`. The token the server answers with replaces
    /// the stored one: signing in sets it, signing out clears it.
    @MainActor
    public func post(action: String, fields: [Field], upload: Upload? = nil) async -> Result<PostResult, Failure> {
        guard validAction(action) else { return .failure(.message("Invalid action destination.")) }
        var h = headers()
        let body: Data
        if let upload {
            let boundary = "Perk-" + UUID().uuidString
            h["Content-Type"] = "multipart/form-data; boundary=" + boundary
            body = upload.multipart(fields, boundary: boundary)
        } else {
            h["Content-Type"] = "application/x-www-form-urlencoded"
            body = Data(Routes.formEncode(fields).utf8)
        }
        let result = await send(HTTPRequest(method: "POST", url: server + action, headers: h, body: body))
        if case .success = result, Task.isCancelled || h["Perk-Link-Host"] != linkHost || h["Authorization"] != headers()["Authorization"] {
            return .failure(.message("This action belongs to a previous session."))
        }
        return result.map { answer in
            if let token = answer["token"] {
                tokens.token = token.string
                downloads.identityChanged()
            }
            return PostResult(redirect: answer["redirect"]?.string)
        }
    }
}

public struct Upload: Sendable {
    public let name: String
    public let filename: String
    public let mime: String
    public let data: Data

    public init(name: String, filename: String, mime: String, data: Data) {
        self.name = name
        self.filename = filename
        self.mime = mime
        self.data = data
    }

    func multipart(_ fields: [Field], boundary: String) -> Data {
        var body = Data()
        func append(_ text: String) { body.append(contentsOf: text.utf8) }
        func quoted(_ value: String) -> String {
            value.replacingOccurrences(of: "\r", with: "%0D").replacingOccurrences(of: "\n", with: "%0A")
                .replacingOccurrences(of: "\"", with: "%22").replacingOccurrences(of: "\\", with: "%5C")
        }
        for field in fields {
            append("--\(boundary)\r\nContent-Disposition: form-data; name=\"\(quoted(field.name))\"\r\n\r\n")
            append(field.value + "\r\n")
        }
        let type = mime.wholeMatch(of: #/[A-Za-z0-9.+-]+\/[A-Za-z0-9.+-]+/#) == nil ? "application/octet-stream" : mime
        append("--\(boundary)\r\nContent-Disposition: form-data; name=\"\(quoted(name))\"; filename=\"\(quoted(filename))\"\r\n")
        append("Content-Type: \(type)\r\n\r\n")
        body.append(data)
        append("\r\n--\(boundary)--\r\n")
        return body
    }
}

public struct UploadState {
    public private(set) var file: Upload?
    public private(set) var status = ""

    public init() {}

    public mutating func pick(_ upload: Upload, maxBytes: Int) {
        guard upload.data.count <= min(16 * 1024 * 1024, maxBytes) else {
            file = nil
            status = "tooLarge"
            return
        }
        file = upload
        status = "uploading"
    }

    public mutating func cancel() { status = "cancelled" }
    public mutating func retry() { if file != nil { status = "uploading" } }

    public mutating func finish(success: Bool) {
        status = success ? "uploaded" : "failed"
        if success { file = nil }
    }
}
