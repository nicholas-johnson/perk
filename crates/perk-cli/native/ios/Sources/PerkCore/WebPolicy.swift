import Foundation

/// Immutable capabilities of a single embedded document. Dynamic values are
/// delivered separately, so changing one cannot replace a document.
public struct WebPolicy: Hashable {
    public let id: String
    public let url: URL
    public let asset: String?
    public let launch: WebLaunch?
    public let scripts: Bool
    public let confirms: Bool
    public let send: [String: String]
    public let receive: [String: String]
    private let external: Set<String>

    public var bridged: Bool { confirms || !send.isEmpty || !receive.isEmpty }

    private static func schema(_ text: String?) -> [String: String]? {
        guard let text else { return [:] }
        var result: [String: String] = [:]
        for item in text.components(separatedBy: ",") {
            let pair = item.components(separatedBy: ":")
            guard pair.count == 2, pair[0].wholeMatch(of: #/[a-zA-Z][a-zA-Z0-9]*/#) != nil,
                  !["ready", "status", "back", "dismiss"].contains(pair[0]), result[pair[0]] == nil,
                  ["string", "number", "boolean"].contains(pair[1]) else { return nil }
            result[pair[0]] = pair[1]
        }
        return result
    }

    private static func origin(_ url: URL) -> String? {
        guard url.scheme == "https", let host = url.host, !host.isEmpty,
              url.user == nil, url.password == nil else { return nil }
        let port = url.port ?? 443
        guard (1...65535).contains(port) else { return nil }
        return "https://" + host.lowercased() + (port == 443 ? "" : ":\(port)")
    }

    public init?(_ w: ResolvedWidget) {
        guard let id = w.attr("id"), !id.isEmpty,
              let send = Self.schema(w.attr("send")),
              let receive = Self.schema(w.attr("receive")) else { return nil }
        confirms = w.attr("guard") == "confirm"
        guard !w.has("guard") || confirms else { return nil }
        self.id = id
        self.send = send
        self.receive = receive
        var origins = Set<String>()
        for name in w.attr("external")?.components(separatedBy: ",") ?? [] {
            guard let link = URL(string: name), link.path.isEmpty, link.query == nil,
                  link.fragment == nil, let origin = Self.origin(link) else { return nil }
            origins.insert(origin)
        }
        external = origins
        asset = w.attr("asset")
        switch w.attr("policy") {
        case "trusted", "restricted":
            scripts = w.attr("policy") == "trusted"
            guard !w.has("asset"), let source = w.attr("src"), let url = URL(string: source),
                  Self.origin(url) != nil, scripts || (!confirms && send.isEmpty && receive.isEmpty) else { return nil }
            self.url = url
        case "local":
            guard !w.has("src"), let asset, asset.hasSuffix(".html"),
                  asset.wholeMatch(of: #/[a-zA-Z0-9_.-]+(\/[a-zA-Z0-9_.-]+)*/#) != nil,
                  !asset.split(separator: "/").contains(where: { $0 == ".." || $0 == "." }),
                  let url = URL(string: "perk-local://shell/" + asset) else { return nil }
            self.url = url
            scripts = true
        default: return nil
        }
        if w.has("grant") || w.has("exchange") {
            guard w.attr("policy") == "trusted",
                  let grant = w.attr("grant"), grant.wholeMatch(of: #/[A-Za-z0-9_-]{16,512}/#) != nil,
                  let raw = w.attr("exchange"), !raw.contains("\\"),
                  let exchange = URL(string: raw, encodingInvalidCharacters: false),
                  Self.origin(exchange) == Self.origin(url), exchange.path.hasPrefix("/"),
                  exchange.query == nil, exchange.fragment == nil,
                  !raw.contains(grant), !url.absoluteString.contains(grant) else { return nil }
            launch = WebLaunch(endpoint: exchange, grant: grant)
        } else {
            launch = nil
        }
    }

    public func allowsExternal(_ target: URL) -> Bool {
        guard let origin = Self.origin(target) else { return false }
        return external.contains(origin)
    }

    public enum Event: Equatable {
        case ready, incompatible, dismiss(String)
        case message(String, String)
    }

    /// Foundation bounds nesting depth when parsing untrusted messages.
    public func event(_ raw: String, instance: String, ready: Bool) -> Event? {
        guard bridged, raw.utf8.count <= 65536,
              let body = try? JSONSerialization.jsonObject(with: Data(raw.utf8)) as? [String: Any],
              body.count == 4, body["instance"] as? String == instance,
              let version = body["version"] as? NSNumber, !Self.boolean(version),
              let name = body["type"] as? String, let value = body["value"] else { return nil }
        guard version == 1 else { return .incompatible }
        if !ready {
            guard name == "ready", let flag = value as? NSNumber,
                  Self.boolean(flag), flag.boolValue else { return nil }
            return .ready
        }
        if confirms, name == "dismiss", let id = value as? String { return .dismiss(id) }
        guard let key = receive.keys.first(where: { sameText($0, name) }) else { return nil }
        switch (receive[key], value) {
        case ("string", let text as String): return .message(key, text)
        case ("boolean", let n as NSNumber) where Self.boolean(n): return .message(key, n.boolValue ? "true" : "false")
        case ("number", let n as NSNumber) where !Self.boolean(n) && n.doubleValue.isFinite:
            return .message(key, Val.numberToString(n.doubleValue))
        default: return nil
        }
    }

    private static func boolean(_ n: NSNumber) -> Bool {
        CFGetTypeID(n) == CFBooleanGetTypeID()
    }

    public func packet(_ name: String, instance: String, widget: ResolvedWidget, request: String? = nil) -> String? {
        let input = widget.attrs["value-" + name]
        if let launch, input?.string?.contains(launch.grant) == true { return nil }
        let value: Any
        switch send[name] {
        case "string": guard let s = input?.string else { return nil }; value = s
        case "number":
            guard let text = input?.string, let n = Double(text), n.isFinite else { return nil }
            value = n
        case "boolean":
            switch input {
            case nil, .bool(false), .string("false"): value = false
            case .bool(true), .string("true"): value = true
            default: return nil
            }
        default:
            if name == "back", confirms, let request {
                value = request
            } else if name == "ready", bridged {
                value = true
            } else { return nil }
        }
        let envelope: [String: Any] = ["type": name, "version": 1, "instance": instance, "value": value]
        guard let data = try? JSONSerialization.data(withJSONObject: envelope, options: [.withoutEscapingSlashes]),
              data.count <= 4 * 1024 * 1024 else { return nil }
        return String(decoding: data, as: UTF8.self)
    }
}

/// An exchange belongs to one installed document. The grant participates
/// in view identity so rotating it destroys the previous cookie store.
public struct WebLaunch: Hashable, CustomStringConvertible, Sendable {
    private let endpoint: URL
    fileprivate let grant: String
    public var description: String { "WebLaunch(redacted)" }

    fileprivate init(endpoint: URL, grant: String) {
        self.endpoint = endpoint
        self.grant = grant
    }

    private final class NoRedirect: NSObject, URLSessionTaskDelegate {
        func urlSession(_ session: URLSession, task: URLSessionTask,
                        willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
                        completionHandler: @escaping @Sendable (URLRequest?) -> Void) {
            completionHandler(nil)
        }
    }

    static func configuration() -> URLSessionConfiguration {
        let config = URLSessionConfiguration.ephemeral
        config.urlCache = nil
        config.urlCredentialStorage = nil
        config.httpCookieStorage = nil
        config.httpShouldSetCookies = false
        config.httpCookieAcceptPolicy = .never
        config.timeoutIntervalForRequest = 15
        return config
    }

    var request: URLRequest {
        var request = URLRequest(url: endpoint)
        request.httpMethod = "POST"
        request.httpShouldHandleCookies = false
        request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        request.httpBody = Data(Routes.formEncode([Field("grant", grant)]).utf8)
        return request
    }

    public func redeem() async throws -> HTTPCookie {
        let session = URLSession(configuration: Self.configuration())
        defer { session.invalidateAndCancel() }
        try Task.checkCancellation()
        let (_, response) = try await session.data(for: request, delegate: NoRedirect())
        try Task.checkCancellation()
        guard let http = response as? HTTPURLResponse, let cookie = cookie(from: http) else {
            throw URLError(.badServerResponse)
        }
        return cookie
    }

    /// Foundation infers Path and accepts missing or duplicate attributes.
    /// Check the original header before accepting the parsed cookie.
    func cookie(from response: HTTPURLResponse) -> HTTPCookie? {
        let name = "__Host-perk-embed"
        guard response.url == endpoint, (200..<300).contains(response.statusCode),
              let header = response.value(forHTTPHeaderField: "Set-Cookie"),
              header.utf8.count <= 4096,
              header.utf8.allSatisfy({ (32...126).contains($0) }) else { return nil }
        let fields = header.components(separatedBy: ";").map { $0.trimmingCharacters(in: .whitespaces) }
        guard let pair = fields.first, pair.hasPrefix(name + "="), pair.count > name.count + 1,
              !pair.contains(","), !pair.contains(" ") else { return nil }
        var attributes: [String: String] = [:]
        for field in fields.dropFirst() {
            let parts = field.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false)
            guard let key = parts.first?.lowercased(), attributes[key] == nil else { return nil }
            let value = parts.count == 2 ? String(parts[1]) : ""
            switch key {
            case "secure", "httponly": guard parts.count == 1 else { return nil }
            case "path": guard value == "/" else { return nil }
            case "samesite": guard ["lax", "strict"].contains(value.lowercased()) else { return nil }
            case "max-age": guard let seconds = Int(value), seconds > 0 else { return nil }
            case "expires":
                guard !value.contains("="), !value.isEmpty else { return nil }
            default: return nil
            }
            attributes[key] = value
        }
        guard ["secure", "httponly", "path", "samesite"].allSatisfy({ attributes[$0] != nil }) else { return nil }
        let cookies = HTTPCookie.cookies(withResponseHeaderFields: ["Set-Cookie": header], for: endpoint)
        guard cookies.count == 1, let cookie = cookies.first, cookie.name == name, !cookie.value.isEmpty,
              cookie.domain == endpoint.host, cookie.path == "/", cookie.isHTTPOnly, cookie.isSecure,
              cookie.expiresDate.map({ $0 > Date() }) ?? (attributes["expires"] == nil && attributes["max-age"] == nil)
        else { return nil }
        return cookie
    }
}
