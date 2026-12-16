import Foundation

/// Immutable capabilities of a single embedded document. Dynamic values are
/// delivered separately, so changing one cannot replace a document.
public struct WebPolicy: Hashable {
    public let id: String
    public let url: URL
    public let asset: String?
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
