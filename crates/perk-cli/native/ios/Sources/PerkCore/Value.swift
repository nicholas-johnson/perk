import Foundation

/// True when two strings hold the same code units. Swift's `==` also calls
/// `"é"` and `"e"` + U+0301 equal. JavaScript and the server do not.
public func sameText(_ a: String, _ b: String) -> Bool {
    a.utf8.elementsEqual(b.utf8)
}

/// A template value. It follows JavaScript's rules for truthiness, equality,
/// comparison and text, which are the rules the Perk server renders with
/// (`crates/perk/src/js.rs`). The phone and the server must print the same
/// thing for the same data.
public indirect enum Val: Sendable {
    case undefined
    case null
    case bool(Bool)
    case num(Double)
    case str(String)
    case list([Val])
    case obj([String: Val])

    /// A value as a source's data arrives.
    public init(json: JSON) {
        switch json {
        case .null: self = .null
        case .bool(let b): self = .bool(b)
        case .number(let n): self = .num(n)
        case .string(let s): self = .str(s)
        case .array(let a): self = .list(a.map(Val.init(json:)))
        case .object(let o): self = .obj(o.mapValues(Val.init(json:)))
        }
    }

    /// JavaScript `Boolean(v)`.
    public var truthy: Bool {
        switch self {
        case .undefined, .null: return false
        case .bool(let b): return b
        case .num(let n): return !(n == 0 || n.isNaN)
        case .str(let s): return !s.isEmpty
        case .list, .obj: return true
        }
    }

    /// A field of an object. Anything else, or a missing field, is `undefined`.
    public func get(_ key: String) -> Val {
        if case .obj(let fields) = self { return fields[key] ?? .undefined }
        return .undefined
    }

    /// `.length`: items in a list, fields in an object, UTF-16 code units in
    /// a string, and 0 for anything else.
    public var length: Int {
        switch self {
        case .list(let items): return items.count
        case .obj(let fields): return fields.count
        case .str(let s): return s.utf16.count
        default: return 0
        }
    }

    /// JavaScript `Number(v)`, for the cases a template can reach.
    public var number: Double {
        switch self {
        case .undefined, .obj: return .nan
        case .list: return Val.parseNumber(text)
        case .null: return 0
        case .bool(let b): return b ? 1 : 0
        case .num(let n): return n
        case .str(let s): return Val.parseNumber(s)
        }
    }

    /// The text a template shows. `null` and `undefined` are empty.
    public var text: String {
        switch self {
        case .undefined, .null: return ""
        case .bool(let b): return b ? "true" : "false"
        case .num(let n): return Val.numberToString(n)
        case .str(let s): return s
        case .list(let items): return items.map(\.text).joined(separator: ",")
        case .obj: return "[object Object]"
        }
    }

    /// JavaScript `String(v)`, which `+=` uses. `null` is `"null"` here.
    public var jsString: String {
        switch self {
        case .undefined: return "undefined"
        case .null: return "null"
        case .list(let items):
            return items.map { item -> String in
                switch item {
                case .undefined, .null: return ""
                default: return item.jsString
                }
            }.joined(separator: ",")
        default: return text
        }
    }

    /// JavaScript `a === b`. Lists and objects are never equal.
    public static func strictEquals(_ a: Val, _ b: Val) -> Bool {
        switch (a, b) {
        case (.undefined, .undefined), (.null, .null): return true
        case (.bool(let x), .bool(let y)): return x == y
        case (.num(let x), .num(let y)): return x == y
        case (.str(let x), .str(let y)): return sameText(x, y)
        default: return false
        }
    }

    public enum Order { case less, equal, greater }

    /// The comparison behind `<`, `<=`, `>` and `>=`. Two strings compare by
    /// UTF-16 code unit. Anything else compares as numbers, and `nil` means
    /// one side is `NaN`, so every operator is false.
    public static func compare(_ a: Val, _ b: Val) -> Order? {
        if case .str(let x) = a, case .str(let y) = b {
            if sameText(x, y) { return .equal }
            return x.utf16.lexicographicallyPrecedes(y.utf16) ? .less : .greater
        }
        let (x, y) = (a.number, b.number)
        if x.isNaN || y.isNaN { return nil }
        return x < y ? .less : (x > y ? .greater : .equal)
    }

    /// JavaScript `a + b`: text if either side is a string, a list or an
    /// object, and a number otherwise.
    public static func add(_ a: Val, _ b: Val) -> Val {
        func stringy(_ v: Val) -> Bool {
            switch v {
            case .str, .list, .obj: return true
            default: return false
            }
        }
        if stringy(a) || stringy(b) { return .str(a.jsString + b.jsString) }
        return .num(a.number + b.number)
    }

    /// The characters Rust's `str::trim` removes: Unicode `White_Space`.
    private static func isWhiteSpace(_ c: Unicode.Scalar) -> Bool {
        switch c.value {
        case 0x09...0x0D, 0x20, 0x85, 0xA0, 0x1680, 0x2000...0x200A, 0x2028, 0x2029, 0x202F, 0x205F, 0x3000: return true
        default: return false
        }
    }

    static func parseNumber(_ s: String) -> Double {
        var scalars = Array(s.unicodeScalars)
        while let first = scalars.first, isWhiteSpace(first) { scalars.removeFirst() }
        while let last = scalars.last, isWhiteSpace(last) { scalars.removeLast() }
        if scalars.isEmpty { return 0 }
        guard scalars.allSatisfy(\.isASCII) else { return .nan }
        let t = String(String.UnicodeScalarView(scalars))
        if t == "Infinity" || t == "+Infinity" { return .infinity }
        if t == "-Infinity" { return -.infinity }

        // [+-] digits [. digits] [e [+-] digits], with a digit somewhere in
        // the first part.
        let b = Array(t.utf8)
        var i = 0
        func digit(_ at: Int) -> Bool { at < b.count && b[at] >= 0x30 && b[at] <= 0x39 }
        var negative = false
        if i < b.count, b[i] == UInt8(ascii: "+") || b[i] == UInt8(ascii: "-") {
            negative = b[i] == UInt8(ascii: "-")
            i += 1
        }
        var whole = ""
        while digit(i) {
            whole.append(Character(Unicode.Scalar(b[i])))
            i += 1
        }
        var fraction = ""
        if i < b.count, b[i] == UInt8(ascii: ".") {
            i += 1
            while digit(i) {
                fraction.append(Character(Unicode.Scalar(b[i])))
                i += 1
            }
        }
        if whole.isEmpty && fraction.isEmpty { return .nan }
        var exponent = ""
        if i < b.count, b[i] == UInt8(ascii: "e") || b[i] == UInt8(ascii: "E") {
            i += 1
            if i < b.count, b[i] == UInt8(ascii: "+") || b[i] == UInt8(ascii: "-") {
                exponent.append(Character(Unicode.Scalar(b[i])))
                i += 1
            }
            let from = i
            while digit(i) {
                exponent.append(Character(Unicode.Scalar(b[i])))
                i += 1
            }
            if i == from { return .nan }
        }
        if i != b.count { return .nan }
        let canonical = (whole.isEmpty ? "0" : whole) + "." + (fraction.isEmpty ? "0" : fraction) + (exponent.isEmpty ? "" : "e" + exponent)
        guard let magnitude = Double(canonical) else { return .nan }
        return negative ? -magnitude : magnitude
    }

    /// JavaScript `Number.prototype.toString()`.
    public static func numberToString(_ n: Double) -> String {
        if n.isNaN { return "NaN" }
        if n.isInfinite { return n > 0 ? "Infinity" : "-Infinity" }
        if n == 0 { return "0" }
        // Swift prints the shortest digits that read back as the same
        // double, which are the digits JavaScript prints. Only where the
        // decimal point goes differs.
        let printed = "\(n.magnitude)"
        var mantissa = printed
        var exponent = 0
        if let e = printed.firstIndex(where: { $0 == "e" || $0 == "E" }) {
            mantissa = String(printed[..<e])
            exponent = Int(printed[printed.index(after: e)...]) ?? 0
        }
        let parts = mantissa.split(separator: ".", omittingEmptySubsequences: false)
        let whole = String(parts[0])
        let fraction = parts.count > 1 ? String(parts[1]) : ""
        var digits = Array(whole + fraction)
        // The value is 0.digits × 10^point.
        var point = whole.count + exponent
        while digits.count > 1, digits.first == "0" {
            digits.removeFirst()
            point -= 1
        }
        while digits.count > 1, digits.last == "0" {
            digits.removeLast()
        }
        let k = digits.count
        var out: String
        if k <= point, point <= 21 {
            out = String(digits) + String(repeating: "0", count: point - k)
        } else if point > 0, point <= 21 {
            out = String(digits[..<point]) + "." + String(digits[point...])
        } else if point > -6, point <= 0 {
            out = "0." + String(repeating: "0", count: -point) + String(digits)
        } else {
            let e = point - 1
            let sign = e < 0 ? "-" : "+"
            out = String(digits[0]) + (k > 1 ? "." + String(digits[1...]) : "") + "e" + sign + String(abs(e))
        }
        return n < 0 ? "-" + out : out
    }
}
