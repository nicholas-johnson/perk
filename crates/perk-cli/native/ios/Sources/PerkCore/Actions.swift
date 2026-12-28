import Foundation

/// One invocation. Locals and arguments belong to the invocation. State is read
/// again after each suspension so a completion can detect subsequent edits.
@MainActor
struct ActionProgram {
    let name: String
    let steps: [JSON]
    let arguments: [(String, Val)]
    let key: String

    init?(_ bound: Bound, source: Screen, value: String?) {
        let h = bound.handler
        guard let name = h["run"]?.string, let fn = source.document["functions"]?[name] else { return nil }
        var bindings = bound.bindings
        if let param = h["param"]?.string {
            guard let value else { return nil }
            let input: Val
            switch h["inputType"]?.string {
            case "boolean":
                guard let b = Bool(value) else { return nil }
                input = .bool(b)
            case "number":
                guard let n = Double(value), n.isFinite else { return nil }
                input = .num(n)
            default: input = .str(value)
            }
            bindings.append((param, input))
        }
        let scope = Scope(state: source.state, params: source.params, bindings: bindings)
        var inputs = bound.bindings.filter { $0.0.hasPrefix("@") || $0.0 == "#" }
        for (i, p) in (fn["params"]?.array ?? []).enumerated() {
            guard let label = p["name"]?.string, let type = p["type"]?.string else { return nil }
            let arg: Val
            if h["eventInput"]?.bool == true, let value {
                if type == "boolean", let b = Bool(value) { arg = .bool(b) }
                else if type == "number", let n = Double(value), n.isFinite { arg = .num(n) }
                else { arg = .str(value) }
            } else {
                guard let args = h["args"]?.array, i < args.count else { return nil }
                arg = Evaluate.eval(args[i], scope)
            }
            switch (type, arg) {
            case ("boolean", .bool), ("string", .str), ("number", .num), ("object",.obj), ("list",.list): break
            default: return nil
            }
            inputs.append((label, arg))
        }
        self.name = name
        steps = fn["steps"]?.array ?? []
        arguments = inputs
        key = name + (JSON.array(inputs.map { $0.1.json }).encoded ?? "")
    }

    func run(read: () -> Screen?, write: (String, Val) -> Void,
             effect: (String, [JSON]) async -> JSON?) async {
        var locals = arguments
        var stack = [(steps, 0, arguments.count)]
        var calls = [(limit:Int, depth:Int, slot:String?)]()
        while !stack.isEmpty || !calls.isEmpty {
            if let frame = calls.last, frame.limit == stack.count {
                calls.removeLast()
                locals.removeLast(locals.count-frame.depth)
                continue
            }
            guard let (body, i, depth) = stack.popLast() else { return }
            if i >= body.count {
                locals.removeLast(locals.count - depth)
                continue
            }
            guard !Task.isCancelled, let s = read() else { return }
            let scope = Scope(state: s.state, params: s.params, bindings: locals)
            let op = body[i]
            stack.append((body, i + 1, depth))
            var result = Val.undefined
            if op["return"] != nil {
                guard let frame = calls.popLast() else { return }
                stack.removeLast(stack.count-frame.limit)
                locals.removeLast(locals.count-frame.depth)
                if let slot = frame.slot { locals.append((slot,Evaluate.eval(op["value"],scope))) }
                continue
            }
            if let name = op["call"]?.string, let f = s.document["functions"]?[name] {
                guard calls.count < 32 else { return }
                calls.append((stack.count,locals.count,op["let"]?.string))
                for (p,arg) in zip(f["params"]?.array ?? [],op["args"]?.array ?? []) {
                    locals.append((p["name"]?.string ?? "",Evaluate.eval(arg,scope)))
                }
                stack.append((f["steps"]?.array ?? [],0,locals.count))
                continue
            } else if let e = op["trim"] {
                result = .str(Evaluate.eval(e,scope).text.trimmingCharacters(in:.whitespacesAndNewlines))
            } else if let test = op["if"] {
                let branch = Evaluate.eval(test, scope).truthy ? "then" : "else"
                stack.append((op[branch]?.array ?? [], 0, locals.count))
            } else if let name = op["effect"]?.string {
                let args = op["args"]?.array?.map { Evaluate.eval($0, scope).json } ?? []
                guard let reply = await effect(name, args), read() != nil else { return }
                if reply["status"]?.string == nil || (reply["status"]?.string == "success" &&
                    op["resultType"]?.invalidPath(reply["data"], "data") != nil) {
                    result = Val(json: .outcome("unknown"))
                } else { result = Val(json: reply) }
            } else if let expr = op["value"] {
                result = Evaluate.eval(expr, scope)
            } else if let (slot, value) = Evaluate.assign(op, scope, value: nil) {
                write(slot, value)
            } else { return }
            if let n = op["let"]?.string { locals.append((n, result)) }
        }
    }
}

public extension JSON {
    static func outcome(_ status: String, data: JSON = .null) -> JSON {
        .object(["status": .string(status), "data": data])
    }
}
