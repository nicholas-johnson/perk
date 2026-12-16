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
    private final class NoRedirect: NSObject, URLSessionTaskDelegate {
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
        let delegate = request.headers["perk-save"] == "1" ? NoRedirect() : nil
        let (data, response) = try await session.data(for: r, delegate: delegate)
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
    private let transport: Transport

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

    private func headers() -> [String: String] {
        var h = ["Perk-Client": "native", "Perk-App-Version": version, "Accept": "application/json"]
        if let token = tokens.token, !token.isEmpty {
            h["Authorization"] = "Bearer " + token
        }
        return h
    }

    private func send(_ request: HTTPRequest) async -> Result<JSON, Failure> {
        let response: HTTPResponse
        do {
            response = try await transport.send(request)
        } catch {
            return .failure(.message("The server could not be reached. Check your connection and try again."))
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
    public func data(path: String, query: [Field], source: SourceRequest? = nil) async -> Result<[String: JSON], Failure> {
        let relative = Routes.dataURL(path: path, query: query, source: source.map { ($0.name, $0.args) })
        let result = await send(HTTPRequest(method: "GET", url: server + relative, headers: headers(), body: nil))
        return result.map { $0["s"]?.object ?? [:] }
    }

    enum SaveResult { case success, transient, failed }

    /// A preference cannot change session state or follow an action redirect.
    @MainActor
    func savePreference(action: String, fields: [Field]) async -> SaveResult {
        guard action.hasPrefix("/"), !action.hasPrefix("//"), !action.contains("\\") else { return .failed }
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

    /// Posts a `<Button action>`. The token the server answers with replaces
    /// the stored one: signing in sets it, signing out clears it.
    public func post(action: String, fields: [Field]) async -> Result<PostResult, Failure> {
        var h = headers()
        h["Content-Type"] = "application/x-www-form-urlencoded"
        let body = Data(Routes.formEncode(fields).utf8)
        let result = await send(HTTPRequest(method: "POST", url: url(action), headers: h, body: body))
        return result.map { answer in
            if let token = answer["token"] {
                tokens.token = token.string
            }
            return PostResult(redirect: answer["redirect"]?.string)
        }
    }
}
