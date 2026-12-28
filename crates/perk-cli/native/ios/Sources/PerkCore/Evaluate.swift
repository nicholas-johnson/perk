import Foundation

/// The names an expression can read.
///
/// A path's first name is looked up in `bindings`, innermost first: an
/// `{#each}` item and index, a `<DataSource let:…>` binding, and the value
/// an event passes to its handler. Then the route's parameters, then
/// `$state`. A name found nowhere is `undefined`.
public struct Scope {
    public var state: [String: Val]
    public var params: [String: String]
    public var bindings: [(String, Val)]

    public init(state: [String: Val], params: [String: String], bindings: [(String, Val)] = []) {
        self.state = state
        self.params = params
        self.bindings = bindings
    }

    func slot(_ name: String) -> String {
        bindings.last { $0.0 == "@" + name }?.1.text ?? name
    }

    func instance(_ name: String) -> String {
        let parts = name.split(separator: "#")
        guard parts.count == 2, let depth = Int(parts[1]) else { return name }
        return String(parts[0]) + bindings.filter { $0.0 == "#" }.prefix(depth).map { "[\($0.1.text)]" }.joined()
    }

    func lookup(_ name: String) -> Val {
        if let found = bindings.last(where: { $0.0 == name }) { return found.1 }
        if let param = params[name] { return .str(param) }
        return state[slot(name)] ?? state[name] ?? .undefined
    }
}

public enum Evaluate {
    /// Evaluates one expression from a document.
    public static func eval(_ expr: JSON?, _ scope: Scope) -> Val {
        guard let e = expr?.object else { return .undefined }
        if let s = e["lit"]?.string { return .str(s) }
        if let n = e["num"]?.number { return .num(n) }
        if let b = e["bool"]?.bool { return .bool(b) }
        if e["null"] != nil { return .null }
        if let items = e["list"]?.array { return .list(items.map { eval($0, scope) }) }
        if let fields = e["obj"]?.array {
            var out: [String: Val] = [:]
            for field in fields {
                out[field["key"]?.string ?? ""] = eval(field["value"], scope)
            }
            return .obj(out)
        }
        if let inner = e["not"] { return .bool(!eval(inner, scope).truthy) }
        if let test = e["test"] {
            return eval(e[eval(test, scope).truthy ? "yes" : "no"], scope)
        }
        if let op = e["op"]?.string {
            let a = eval(e["left"], scope)
            func rhs() -> Val { eval(e["right"], scope) }
            switch op {
            case "??":
                switch a {
                case .null, .undefined: return rhs()
                default: return a
                }
            case "&&": return a.truthy ? rhs() : a
            case "||": return a.truthy ? a : rhs()
            default: break
            }
            let b = rhs()
            switch op {
            case "abs": return .num(abs(a.number))
            case "floor": return .num(a.number.rounded(.down))
            case "ceil": return .num(a.number.rounded(.up))
            case "trunc": return .num(a.number.rounded(.towardZero))
            case "round":
                let x = a.number
                // JS rounds negative ties toward zero, including -0.5 to -0.
                return .num(x.truncatingRemainder(dividingBy: 1) == -0.5 ? x.rounded(.towardZero) : x.rounded())
            case "min", "max":
                let x = a.number, y = b.number
                if x.isNaN || y.isNaN { return .num(.nan) }
                // A total comparison distinguishes -0 from +0.
                return .num(x.isTotallyOrdered(belowOrEqualTo: y) == (op == "min") ? x : y)
            case "includes":
                guard case .list(let items) = a else { return .bool(false) }
                return .bool(items.contains { item in
                    if case .num(let x) = item, case .num(let y) = b, x.isNaN && y.isNaN { return true }
                    return Val.strictEquals(item, b)
                })
            case "+": return Val.add(a, b)
            case "-": return .num(a.number - b.number)
            case "*": return .num(a.number * b.number)
            case "/": return .num(a.number / b.number)
            case "%": return .num(a.number.truncatingRemainder(dividingBy: b.number))
            case "===": return .bool(Val.strictEquals(a, b))
            case "!==": return .bool(!Val.strictEquals(a, b))
            case "<": return .bool(Val.compare(a, b) == .less)
            case "<=": return .bool(Val.compare(a, b).map { $0 != .greater } ?? false)
            case ">": return .bool(Val.compare(a, b) == .greater)
            case ">=": return .bool(Val.compare(a, b).map { $0 != .less } ?? false)
            default: return .bool(false)
            }
        }
        if let path = e["path"]?.array {
            let names = path.compactMap(\.string)
            guard let root = names.first else { return .undefined }
            var v = scope.lookup(root)
            for seg in names.dropFirst() {
                if seg == "length" {
                    switch v {
                    case .list, .str: v = .num(Double(v.length))
                    default: v = e["optional"] != nil ? v.get(seg) : .num(Double(v.length))
                    }
                } else {
                    v = v.get(seg)
                }
            }
            return v
        }
        return .undefined
    }

    /// What a handler leaves in the `$state` it assigns.
    ///
    /// `handler` is `{"set","op","expr","param"}` from a document. `value` is
    /// what the event passes: the text of a `<TextField>`, and nothing for a press.
    public static func assign(_ handler: JSON, _ scope: Scope, value: String?) -> (name: String, value: Val)? {
        guard let base = handler["set"]?.string, let op = handler["op"]?.string else { return nil }
        let name = scope.slot(base)
        let current = scope.lookup(base)
        var inner = scope
        if let param = handler["param"]?.string, let value {
            let input: Val
            if let schema = handler["inputType"], schema.string == nil {
                guard let json = try? JSON.parse(value), schema.invalidPath(json, "") == nil else { return nil }
                input = Val(json: json)
            } else {
            switch handler["inputType"]?.string {
            case "number":
                guard let n = Double(value), n.isFinite else { return nil }
                input = .num(n)
            case "boolean":
                guard let b = Bool(value) else { return nil }
                input = .bool(b)
            case "string", nil: input = .str(value)
            default: return nil
            }
            }
            inner.bindings.append((param, input))
        }
        func rhs() -> Val { eval(handler["expr"], inner) }
        if let field = handler["field"]?.string {
            return assignRow(handler, inner, name, field, rhs)
        }
        switch op {
        case "=": return (name, rhs())
        case "+=": return (name, Val.add(current, rhs()))
        case "-=": return (name, .num(current.number - rhs().number))
        case "*=": return (name, .num(current.number * rhs().number))
        case "/=": return (name, .num(current.number / rhs().number))
        case "++": return (name, .num(current.number + 1))
        case "--": return (name, .num(current.number - 1))
        default: return nil
        }
    }

    /// Writes one non-key field of the keyed `$state` row named by `keyValue`.
    private static func assignRow(_ handler: JSON, _ scope: Scope, _ name: String, _ field: String, _ rhs: () -> Val) -> (name: String, value: Val)? {
        guard let key = handler["key"]?.string else { return nil }
        let wanted = eval(handler["keyValue"], scope).text
        guard !wanted.isEmpty, case .list(var items) = scope.lookup(handler["set"]?.string ?? name) else { return nil }
        var found: Int?
        for (i, item) in items.enumerated() where item.get(key).text == wanted {
            if found != nil { return nil }
            found = i
        }
        guard let i = found, case .obj(var fields) = items[i] else { return nil }
        let current = items[i].get(field)
        let next: Val
        switch handler["op"]?.string {
        case "=": next = rhs()
        case "+=": next = Val.add(current, rhs())
        case "-=": next = .num(current.number - rhs().number)
        case "*=": next = .num(current.number * rhs().number)
        case "/=": next = .num(current.number / rhs().number)
        default: return nil
        }
        fields[field] = next
        items[i] = .obj(fields)
        return (name, .list(items))
    }
}
