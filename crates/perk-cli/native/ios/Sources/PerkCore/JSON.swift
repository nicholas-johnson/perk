import Foundation

/// A JSON value. Documents, data and the test vectors are all read into this.
///
/// The parser is written out here, not taken from Foundation, so every number
/// is read the same way on every OS version: as the nearest double.
public indirect enum JSON: Equatable, Sendable {
    case null
    case bool(Bool)
    case number(Double)
    case string(String)
    case array([JSON])
    case object([String: JSON])

    public struct ParseError: Error, CustomStringConvertible {
        public let description: String
    }

    public var string: String? {
        if case .string(let s) = self { return s }
        return nil
    }

    public var number: Double? {
        if case .number(let n) = self { return n }
        return nil
    }

    public var bool: Bool? {
        if case .bool(let b) = self { return b }
        return nil
    }

    public var array: [JSON]? {
        if case .array(let a) = self { return a }
        return nil
    }

    public var object: [String: JSON]? {
        if case .object(let o) = self { return o }
        return nil
    }

    public var isNull: Bool {
        if case .null = self { return true }
        return false
    }

    /// A field of an object. Anything else, or a missing field, is `nil`.
    public subscript(key: String) -> JSON? {
        if case .object(let o) = self { return o[key] }
        return nil
    }

    public static func parse(_ text: String) throws -> JSON {
        try parse(Array(text.utf8))
    }

    public static func parse(_ data: Data) throws -> JSON {
        try parse([UInt8](data))
    }

    private static func parse(_ bytes: [UInt8]) throws -> JSON {
        var parser = Parser(bytes: bytes)
        parser.skipSpace()
        let value = try parser.value()
        parser.skipSpace()
        if parser.i != bytes.count {
            throw parser.fail("unexpected text after the value")
        }
        return value
    }

    private struct Parser {
        let bytes: [UInt8]
        var i = 0

        func fail(_ what: String) -> ParseError {
            ParseError(description: "invalid JSON at byte \(i): \(what)")
        }

        mutating func skipSpace() {
            while i < bytes.count, bytes[i] == 0x20 || bytes[i] == 0x0A || bytes[i] == 0x0D || bytes[i] == 0x09 {
                i += 1
            }
        }

        mutating func literal(_ word: String, _ value: JSON) throws -> JSON {
            let w = Array(word.utf8)
            guard i + w.count <= bytes.count, Array(bytes[i..<i + w.count]) == w else {
                throw fail("expected `\(word)`")
            }
            i += w.count
            return value
        }

        mutating func value() throws -> JSON {
            guard i < bytes.count else { throw fail("unexpected end") }
            switch bytes[i] {
            case UInt8(ascii: "{"):
                i += 1
                var out: [String: JSON] = [:]
                skipSpace()
                if i < bytes.count, bytes[i] == UInt8(ascii: "}") {
                    i += 1
                    return .object(out)
                }
                while true {
                    skipSpace()
                    guard i < bytes.count, bytes[i] == UInt8(ascii: "\"") else { throw fail("expected a field name") }
                    let key = try string()
                    skipSpace()
                    guard i < bytes.count, bytes[i] == UInt8(ascii: ":") else { throw fail("expected `:`") }
                    i += 1
                    skipSpace()
                    out[key] = try value()
                    skipSpace()
                    guard i < bytes.count else { throw fail("unclosed object") }
                    if bytes[i] == UInt8(ascii: ",") {
                        i += 1
                    } else if bytes[i] == UInt8(ascii: "}") {
                        i += 1
                        return .object(out)
                    } else {
                        throw fail("expected `,` or `}`")
                    }
                }
            case UInt8(ascii: "["):
                i += 1
                var out: [JSON] = []
                skipSpace()
                if i < bytes.count, bytes[i] == UInt8(ascii: "]") {
                    i += 1
                    return .array(out)
                }
                while true {
                    skipSpace()
                    out.append(try value())
                    skipSpace()
                    guard i < bytes.count else { throw fail("unclosed array") }
                    if bytes[i] == UInt8(ascii: ",") {
                        i += 1
                    } else if bytes[i] == UInt8(ascii: "]") {
                        i += 1
                        return .array(out)
                    } else {
                        throw fail("expected `,` or `]`")
                    }
                }
            case UInt8(ascii: "\""):
                return .string(try string())
            case UInt8(ascii: "t"):
                return try literal("true", .bool(true))
            case UInt8(ascii: "f"):
                return try literal("false", .bool(false))
            case UInt8(ascii: "n"):
                return try literal("null", .null)
            default:
                return try number()
            }
        }

        mutating func number() throws -> JSON {
            let start = i
            while i < bytes.count {
                let b = bytes[i]
                let part = (b >= 0x30 && b <= 0x39) || b == UInt8(ascii: "-") || b == UInt8(ascii: "+") || b == UInt8(ascii: ".") || b == UInt8(ascii: "e") || b == UInt8(ascii: "E")
                if !part { break }
                i += 1
            }
            let text = String(decoding: bytes[start..<i], as: UTF8.self)
            guard !text.isEmpty, let n = Double(text) else { throw fail("expected a value") }
            return .number(n)
        }

        mutating func hex4() throws -> UInt16 {
            guard i + 4 <= bytes.count, let v = UInt16(String(decoding: bytes[i..<i + 4], as: UTF8.self), radix: 16) else {
                throw fail("bad \\u escape")
            }
            i += 4
            return v
        }

        mutating func string() throws -> String {
            i += 1
            var out: [UInt8] = []
            while true {
                guard i < bytes.count else { throw fail("unclosed string") }
                let b = bytes[i]
                i += 1
                if b == UInt8(ascii: "\"") {
                    return String(decoding: out, as: UTF8.self)
                }
                if b != UInt8(ascii: "\\") {
                    out.append(b)
                    continue
                }
                guard i < bytes.count else { throw fail("unclosed string") }
                let e = bytes[i]
                i += 1
                switch e {
                case UInt8(ascii: "n"): out.append(0x0A)
                case UInt8(ascii: "t"): out.append(0x09)
                case UInt8(ascii: "r"): out.append(0x0D)
                case UInt8(ascii: "b"): out.append(0x08)
                case UInt8(ascii: "f"): out.append(0x0C)
                case UInt8(ascii: "u"):
                    var units = [try hex4()]
                    // A high surrogate is followed by `\u` and its low half.
                    if units[0] >= 0xD800, units[0] < 0xDC00, i + 1 < bytes.count, bytes[i] == UInt8(ascii: "\\"), bytes[i + 1] == UInt8(ascii: "u") {
                        i += 2
                        units.append(try hex4())
                    }
                    out.append(contentsOf: Array(String(decoding: units, as: UTF16.self).utf8))
                default:
                    out.append(e)
                }
            }
        }
    }
}

extension JSON: Encodable {
    public func encode(to encoder: Encoder) throws {
        var box = encoder.singleValueContainer()
        switch self {
        case .null: try box.encodeNil()
        case .bool(let v): try box.encode(v)
        case .number(let v): try box.encode(v)
        case .string(let v): try box.encode(v)
        case .array(let v): try box.encode(v)
        case .object(let v): try box.encode(v)
        }
    }

    public var encoded: String? {
        guard let data = try? JSONEncoder().encode(self) else { return nil }
        return String(data: data, encoding: .utf8)
    }
}

extension Val {
    var json: JSON {
        switch self {
        case .undefined, .null: return .null
        case .num(let n): return .number(n)
        case .bool(let v): return .bool(v)
        case .str(let s): return .string(s)
        case .list(let a): return .array(a.map(\.json))
        case .obj(let o): return .object(o.mapValues(\.json))
        }
    }
}

extension JSON {
    /// Validate the complete payload before mounting a view or dispatching an event.
    func invalidPath(_ value: JSON?, _ path: String) -> String? {
        switch self {
        case .string("string"): return value?.string != nil ? nil : path
        case .string("number"): return value?.number?.isFinite == true ? nil : path
        case .string("boolean"): return value?.bool != nil ? nil : path
        case .array(let schema):
            guard let item = schema.first, let values = value?.array else { return path }
            for (i, v) in values.enumerated() {
                if let error = item.invalidPath(v, "\(path)[\(i)]") { return error }
            }
            return nil
        case .object(let fields):
            guard let record = value?.object else { return path }
            for key in fields.keys.sorted() {
                if let error = fields[key]?.invalidPath(record[key], path + "." + key) { return error }
            }
            return record.count == fields.count ? nil : path
        default: return path
        }
    }
}
