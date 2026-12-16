import CryptoKit
import Foundation

public struct NativeTab: Sendable {
    public let label: String
    public let path: String
}

public struct Platform: Sendable {
    public let tabs: [NativeTab]
    public let hosts: Set<String>
    public let callback: String?
    public let start: String?
    public let finish: String?
    public let push: String?

    public init(_ json: JSON = .null) {
        tabs = (json["tabs"]?.array ?? []).compactMap { tab in
            guard let label = tab["label"]?.string, let path = tab["path"]?.string else { return nil }
            return NativeTab(label: label, path: path)
        }
        hosts = Set((json["link_hosts"]?.array ?? []).compactMap(\.string))
        callback = json["auth_callback"]?.string
        start = json["auth_start"]?.string
        finish = json["auth_finish"]?.string
        push = json["push_action"]?.string
    }

    public enum Delivery: String { case reject, link, callback }

    /// Check the URL before parsing can normalise away an ambiguous authority
    /// or path. A callback can never fall through to ordinary app navigation.
    public func classify(_ raw: String) -> Delivery {
        guard raw.hasPrefix("https://"), !raw.utf8.contains(where: { $0 <= 32 || $0 == 127 || $0 == 92 }),
              let parts = URLComponents(string: raw, encodingInvalidCharacters: false),
              let host = parts.host, raw.hasPrefix("https://" + host + "/"),
              host == host.lowercased(), parts.user == nil, parts.password == nil, parts.port == nil else { return .reject }
        let path = parts.percentEncodedPath.lowercased()
        guard !path.isEmpty, !path.contains("//"), !path.contains("%2f"), !path.contains("%5c"), !path.contains("%2e"),
              !path.split(separator: "/").contains(where: { $0 == "." || $0 == ".." }),
              !parts.path.utf8.contains(where: { $0 < 32 || $0 == 127 }) else { return .reject }
        if let callback, URL(string: callback)?.host == host {
            return parts.fragment == nil && "https://" + host + parts.percentEncodedPath == callback ? .callback : .reject
        }
        return hosts.contains(host) ? .link : .reject
    }

    public func path(for raw: String) -> String? {
        guard classify(raw) == .link, let parts = URLComponents(string: raw) else { return nil }
        var query = parts.percentEncodedQuery ?? ""
        if let fragment = parts.fragment, !fragment.isEmpty,
           !Routes.parseQuery(query).contains(where: { $0.name == "fragment" }) {
            if !query.isEmpty { query += "&" }
            query += Routes.formEncode([Field("fragment", fragment)])
        }
        return parts.percentEncodedPath + (query.isEmpty ? "" : "?" + query)
    }
}

private extension Data {
    var urlSafe: String {
        base64EncodedString().replacingOccurrences(of: "+", with: "-")
            .replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "")
    }
}

/// One ephemeral browser sign-in. Only the challenge and state travel in
/// the launch URL. The verifier goes directly to the application's server.
struct Authentication {
    let state = UUID().uuidString
    let verifier = Data((0..<32).map { _ in UInt8.random(in: 0...255) }).urlSafe

    func launch(_ config: AppConfig) -> URL? {
        guard let start = config.platform.start, start.hasPrefix("/"), config.server.hasPrefix("https://") else { return nil }
        let challenge = Data(SHA256.hash(data: Data(verifier.utf8))).urlSafe
        return URL(string: config.server + start + "?state=" + state + "&challenge=" + challenge)
    }

    func exchange(_ raw: String, platform: Platform) -> [Pair]? {
        guard platform.classify(raw) == .callback,
              let items = URLComponents(string: raw)?.queryItems, items.count == 2,
              items.first(where: { $0.name == "state" })?.value == state,
              let code = items.first(where: { $0.name == "code" })?.value, !code.isEmpty else { return nil }
        return [Pair("code", code), Pair("state", state), Pair("verifier", verifier)]
    }
}
