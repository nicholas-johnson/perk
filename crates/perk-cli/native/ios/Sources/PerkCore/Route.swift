import Foundation

/// One screen's route, as `screens.json` lists it.
public struct Route: Equatable, Sendable {
    /// `/blog/{slug}`, `/users/{id=int}`, `/docs/{*path}`.
    public let path: String
    /// The dynamic segments' names, in path order.
    public let params: [String]
    /// The ones that may be absent. A missing one is `""`.
    public let optional: [String]

    public init(path: String, params: [String] = [], optional: [String] = []) {
        self.path = path
        self.params = params
        self.optional = optional
    }
}

/// A name and a value, in order: a query string, a form, route parameters.
public struct Field: Equatable, Sendable {
    public let name: String
    public let value: String

    public init(_ name: String, _ value: String) {
        self.name = name
        self.value = value
    }

    public static func == (a: Field, b: Field) -> Bool {
        sameText(a.name, b.name) && sameText(a.value, b.value)
    }
}

/// Where an `href`, or the `redirect` an action answers with, leads.
public enum Target: Equatable, Sendable {
    /// A screen in the app: the route's index, the path as it was written
    /// without a trailing slash, every parameter of the route, and the query
    /// without the framework's `__` keys.
    case screen(route: Int, path: String, params: [Field], query: [Field])
    /// A path on the app's server that has no screen. The browser opens it.
    case web(url: String)
    /// Another site, or another scheme such as `mailto:`.
    case external(url: String)
    /// Nothing to follow: an empty link, a `#fragment`, or a relative path.
    case none
}

/// Route matching and the URLs a screen loads its data from.
///
/// Everything here works on UTF-8 bytes. Swift compares strings by
/// grapheme, so `"/"` followed by a combining accent is not a `"/"` to
/// `String.split`. A URL is bytes.
public enum Routes {
    private typealias Bytes = [UInt8]

    private static let slash = UInt8(ascii: "/")
    private static let question = UInt8(ascii: "?")
    private static let hash = UInt8(ascii: "#")

    private static func text<S: Sequence>(_ bytes: S) -> String where S.Element == UInt8 {
        String(decoding: Array(bytes), as: UTF8.self)
    }

    /// Splits on one byte, keeping empty pieces, as Rust's `str::split` does.
    private static func split(_ b: Bytes, on separator: UInt8) -> [Bytes] {
        b.split(separator: separator, omittingEmptySubsequences: false).map(Array.init)
    }

    /// The bytes before and after the first `separator`.
    private static func splitOnce(_ b: Bytes, _ separator: UInt8) -> (Bytes, Bytes)? {
        guard let at = b.firstIndex(of: separator) else { return nil }
        return (Array(b[..<at]), Array(b[(at + 1)...]))
    }

    private static func hex(_ b: UInt8) -> UInt8? {
        switch b {
        case 0x30...0x39: return b - 0x30
        case 0x41...0x46: return b - 0x41 + 10
        case 0x61...0x66: return b - 0x61 + 10
        default: return nil
        }
    }

    private static func percentDecode(_ b: Bytes) -> String {
        var out: Bytes = []
        out.reserveCapacity(b.count)
        var i = 0
        while i < b.count {
            if b[i] == UInt8(ascii: "%"), i + 2 < b.count, let hi = hex(b[i + 1]), let lo = hex(b[i + 2]) {
                out.append(hi * 16 + lo)
                i += 3
            } else {
                out.append(b[i])
                i += 1
            }
        }
        return text(out)
    }

    /// Decodes `%XX`. A `%` that does not start two hex digits stays as it
    /// is, and bytes that are not UTF-8 become U+FFFD.
    public static func percentDecode(_ s: String) -> String {
        percentDecode(Array(s.utf8))
    }

    private static func parseQuery(_ raw: Bytes) -> [Field] {
        let raw = raw.first == question ? Array(raw.dropFirst()) : raw
        func decode(_ b: Bytes) -> String {
            percentDecode(b.map { $0 == UInt8(ascii: "+") ? 0x20 : $0 })
        }
        return split(raw, on: UInt8(ascii: "&")).filter { !$0.isEmpty }.map { piece in
            if let (k, v) = splitOnce(piece, UInt8(ascii: "=")) {
                return Field(decode(k), decode(v))
            }
            return Field(decode(piece), "")
        }
    }

    /// A query string as pairs: `a=1&b=two+words`. A `+` is a space.
    public static func parseQuery(_ raw: String) -> [Field] {
        parseQuery(Array(raw.utf8))
    }

    /// Pairs as `application/x-www-form-urlencoded`, the way a browser's
    /// `URLSearchParams` writes them: letters, digits and `*-._` stay, a
    /// space is `+`, and every other byte is `%XX` in capitals.
    public static func formEncode(_ pairs: [Field]) -> String {
        let digits = Array("0123456789ABCDEF".utf8)
        func part(_ s: String, _ out: inout Bytes) {
            for b in s.utf8 {
                switch b {
                case 0x41...0x5A, 0x61...0x7A, 0x30...0x39, UInt8(ascii: "*"), UInt8(ascii: "-"), UInt8(ascii: "."), UInt8(ascii: "_"):
                    out.append(b)
                case 0x20:
                    out.append(UInt8(ascii: "+"))
                default:
                    out.append(UInt8(ascii: "%"))
                    out.append(digits[Int(b >> 4)])
                    out.append(digits[Int(b & 15)])
                }
            }
        }
        var out: Bytes = []
        for (i, pair) in pairs.enumerated() {
            if i > 0 { out.append(UInt8(ascii: "&")) }
            part(pair.name, &out)
            out.append(UInt8(ascii: "="))
            part(pair.value, &out)
        }
        return text(out)
    }

    /// The name inside `{name}`, or inside `{*name}` when `rest` is set.
    private static func paramName(_ seg: Bytes, rest: Bool = false) -> String? {
        let open: Bytes = rest ? [UInt8(ascii: "{"), UInt8(ascii: "*")] : [UInt8(ascii: "{")]
        guard seg.count > open.count, seg.starts(with: open), seg.last == UInt8(ascii: "}") else { return nil }
        return text(seg[open.count..<(seg.count - 1)])
    }

    /// Every path a route answers: an optional segment may be left out.
    private static func expand(_ route: Route) -> [[Bytes]] {
        guard route.optional.count <= 8 else { return [] }
        let segs = split(Array(route.path.utf8), on: slash).filter { !$0.isEmpty }
        var out: [[Bytes]] = []
        for mask in 0..<(1 << route.optional.count) {
            let kept = segs.filter { seg in
                guard let key = paramName(seg) else { return true }
                let name = key.prefix { $0 != "=" }
                guard let i = route.optional.firstIndex(where: { $0.utf8.elementsEqual(name.utf8) }) else { return true }
                return mask & (1 << i) != 0
            }
            if !out.contains(kept) { out.append(kept) }
        }
        return out
    }

    private static func accepts(_ kind: Substring, _ value: String) -> Bool {
        switch kind {
        case "int": return value.utf8.allSatisfy { (48...57).contains($0) }
        case "alpha": return value.utf8.allSatisfy { (65...90).contains($0) || (97...122).contains($0) }
        case "uuid":
            return value.utf8.count == 36 && value.utf8.enumerated().allSatisfy { i, b in
                [8, 13, 18, 23].contains(i) ? b == UInt8(ascii: "-") : hex(b) != nil
            }
        default: return false
        }
    }

    /// Smaller ranks win: literal, matched, plain, matched optional, optional, rest.
    private static func match(_ pattern: [Bytes], _ segs: [String], _ optional: [String]) -> (rank: [UInt8], found: [Field])? {
        var rank: [UInt8] = []
        var found: [Field] = []
        for (i, pat) in pattern.enumerated() {
            if let name = paramName(pat, rest: true) {
                // A rest parameter takes one or more trailing segments.
                if i + 1 != pattern.count || segs.count <= i { return nil }
                rank.append(5)
                found.append(Field(name, segs[i...].joined(separator: "/")))
                return (rank, found)
            }
            guard i < segs.count else { return nil }
            let seg = segs[i]
            if let key = paramName(pat) {
                let parts = key.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false)
                let name = String(parts[0])
                if parts.count == 2 && !accepts(parts[1], seg) { return nil }
                let base: UInt8 = optional.contains(name) ? 3 : 1
                rank.append(parts.count == 2 ? base : base + 1)
                found.append(Field(name, seg))
            } else if pat.elementsEqual(seg.utf8) {
                rank.append(0)
            } else {
                return nil
            }
        }
        return segs.count == pattern.count ? (rank, found) : nil
    }

    private static func find(_ routes: [Route], _ path: Bytes) -> (route: Int, params: [Field])? {
        let path = trimPath(path)
        guard !zip(path, path.dropFirst()).contains(where: { $0 == slash && $1 == slash }) else { return nil }
        let segs = split(path, on: slash).filter { !$0.isEmpty }.map { percentDecode($0) }
        var best: (rank: [UInt8], index: Int, found: [Field])?
        for (index, route) in routes.enumerated() {
            for pattern in expand(route) {
                guard let (rank, found) = match(pattern, segs, route.optional) else { continue }
                if let current = best {
                    if rank == current.rank {
                        let previous = routes[current.index]
                        let omitted = route.params.count - found.count
                        let prior = previous.params.count - current.found.count
                        if omitted > prior || (omitted == prior && !route.path.utf8.lexicographicallyPrecedes(previous.path.utf8)) { continue }
                    } else if !rank.lexicographicallyPrecedes(current.rank) { continue }
                }
                best = (rank, index, found)
            }
        }
        guard let best else { return nil }
        // Every parameter of the route has a value. An optional one left out is "".
        let params = routes[best.index].params.map { name in
            Field(name, best.found.first(where: { sameText($0.name, name) })?.value ?? "")
        }
        return (best.index, params)
    }

    /// The screen a path opens, with its parameters. Among several routes
    /// that match, the most exact one wins, compared segment by segment from
    /// the left; ties favor fewer omissions, then the lexical path.
    public static func find(_ routes: [Route], _ path: String) -> (route: Int, params: [Field])? {
        find(routes, Array(path.utf8))
    }

    /// A path without its trailing slash. The root stays `/`.
    private static func trimPath(_ path: Bytes) -> Bytes {
        var p = path
        while p.last == slash { p.removeLast() }
        return p.isEmpty ? [slash] : p
    }

    private static func hasScheme(_ href: Bytes) -> Bool {
        guard let (scheme, _) = splitOnce(href, UInt8(ascii: ":")), let first = scheme.first else { return false }
        func letter(_ c: UInt8) -> Bool { (c >= 0x61 && c <= 0x7A) || (c >= 0x41 && c <= 0x5A) }
        func digit(_ c: UInt8) -> Bool { c >= 0x30 && c <= 0x39 }
        return letter(first) && scheme.dropFirst().allSatisfy { letter($0) || digit($0) || $0 == UInt8(ascii: "+") || $0 == UInt8(ascii: ".") || $0 == UInt8(ascii: "-") }
    }

    private static func isLayoutByte(_ b: UInt8) -> Bool {
        b == 0x20 || b == 0x09 || b == 0x0A || b == 0x0D || b == 0x0C
    }

    /// Where `href` leads from the screen at `current`, which is that screen's path.
    public static func target(_ routes: [Route], current: String, href: String) -> Target {
        var href = Array(href.utf8)
        while let first = href.first, isLayoutByte(first) { href.removeFirst() }
        while let last = href.last, isLayoutByte(last) { href.removeLast() }
        if href.isEmpty || href.first == hash { return .none }
        // `?show=open` is this screen again, with another query.
        if href.first == question {
            let current = Array(current.utf8)
            let end = current.firstIndex(where: { $0 == question || $0 == hash }) ?? current.count
            href = trimPath(Array(current[..<end])) + href
        }
        if href.starts(with: [slash, slash]) { return .external(url: "https:" + text(href)) }
        if href.first == slash {
            let withoutFragment = split(href, on: hash).first ?? href
            let (rawPath, rawQuery) = splitOnce(withoutFragment, question) ?? (withoutFragment, [])
            let path = trimPath(rawPath)
            guard let (route, params) = find(routes, path) else { return .web(url: text(href)) }
            let query = parseQuery(rawQuery).filter { !$0.name.utf8.starts(with: "__".utf8) }
            return .screen(route: route, path: text(path), params: params, query: query)
        }
        return hasScheme(href) ? .external(url: text(href)) : .none
    }

    /// The URL a screen's data is read from, relative to the server.
    ///
    /// With no `source` it loads every `load="server"` source of the screen.
    /// With one, it loads that `load="client"` source with its arguments,
    /// which replace query keys of the same name. An argument that is `nil`
    /// removes its key, and the server then uses the `$state`'s initial value.
    public static func dataURL(path: String, query: [Field], source: (name: String, args: [Pair])? = nil) -> String {
        let path = text(trimPath(Array(path.utf8)))
        var pairs = query.filter { !$0.name.utf8.starts(with: "__".utf8) }
        if let source {
            for arg in source.args {
                pairs.removeAll { sameText($0.name, arg.name) }
                if let text = arg.text { pairs.append(Field(arg.name, text)) }
            }
        }
        pairs.append(Field("__client", "native"))
        if let source { pairs.append(Field("__only", source.name)) }
        return (path == "/" ? "" : path) + "/__data.json?" + formEncode(pairs)
    }
}
