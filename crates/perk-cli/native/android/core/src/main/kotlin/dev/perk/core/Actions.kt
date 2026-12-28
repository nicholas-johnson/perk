package dev.perk.core

fun outcome(status: String, data: Json = Json.Null): Json =
    Json.Obj(mapOf("status" to Json.Str(status), "data" to data))

/** Arguments are captured on entry. Always read current state after an await. */
internal class ActionProgram private constructor(
    name: String,
    private val steps: List<Json>,
    val inputs: List<Pair<String, Val>>,
) {
    val key = name + Json.Arr(inputs.map { it.second.json() }).encoded()

    companion object {
        fun bind(bound: Bound, source: Screen, value: String?): ActionProgram? {
            val h = bound.handler
            val name = h["run"]?.string ?: return null
            val fn = source.document["functions"]?.get(name) ?: return null
            val bindings = bound.bindings.toMutableList()
            h["param"]?.string?.let { param ->
                val input = value ?: return null
                bindings.add(param to when (h["inputType"]?.string) {
                    "boolean" -> Val.Bool(input.toBooleanStrictOrNull() ?: return null)
                    "number" -> Val.Num(input.toDoubleOrNull()?.takeIf { it.isFinite() } ?: return null)
                    else -> Val.Str(input)
                })
            }
            val scope = Scope(source.state, source.params, bindings)
            val inputs = bound.bindings.filter { it.first.startsWith("@") || it.first == "#" }.toMutableList()
            for ((i, p) in fn["params"]?.array.orEmpty().withIndex()) {
                val label = p["name"]?.string ?: return null
                val type = p["type"]?.string ?: return null
                val arg = if (h["eventInput"]?.bool == true && value != null) {
                    when (type) {
                        "boolean" -> Val.Bool(value.toBooleanStrictOrNull() ?: return null)
                        "number" -> Val.Num(value.toDoubleOrNull()?.takeIf { it.isFinite() } ?: return null)
                        else -> Val.Str(value)
                    }
                } else Evaluate.eval(h["args"]?.array?.getOrNull(i), scope)
                if (!(type == "boolean" && arg is Val.Bool || type == "number" && arg is Val.Num ||
                        type == "string" && arg is Val.Str || type == "object" && arg is Val.Obj || type == "list" && arg is Val.Arr)) return null
                inputs.add(label to arg)
            }
            return ActionProgram(name, fn["steps"]?.array.orEmpty(), inputs)
        }
    }

    suspend fun run(read: () -> Screen?, write: (String, Val) -> Unit,
                    effect: suspend (String, List<Json>) -> Json?) {
        val locals = inputs.toMutableList()
        var returned: Val? = null
        var nesting = 0
        suspend fun block(body: List<Json>): Boolean {
            val depth = locals.size
            for (op in body) {
                val s = read() ?: return false
                val scope = Scope(s.state, s.params, locals)
                var result: Val = Val.Undefined
                when {
                    op["return"] != null -> {
                        returned = Evaluate.eval(op["value"], scope)
                        return false
                    }
                    op["trim"] != null -> result = Val.Str(Evaluate.eval(op["trim"], scope).text.trim())
                    op["call"] != null -> {
                        val fn = s.document["functions"]?.get(op["call"]?.string ?: return false) ?: return false
                        if (++nesting > 32) return false
                        val start = locals.size
                        val args = op["args"]?.array.orEmpty().map { Evaluate.eval(it, scope) }
                        for ((p,arg) in fn["params"]?.array.orEmpty().zip(args)) locals.add((p["name"]?.string ?: return false) to arg)
                        returned = null
                        if (!block(fn["steps"]?.array.orEmpty()) && returned == null) return false
                        result = returned ?: Val.Undefined
                        returned = null
                        locals.subList(start, locals.size).clear()
                        nesting--
                    }
                    op["if"] != null -> {
                        val branch = if (Evaluate.eval(op["if"], scope).truthy) "then" else "else"
                        if (!block(op[branch]?.array.orEmpty())) return false
                    }
                    op["effect"] != null -> {
                        val args = op["args"]?.array.orEmpty().map { Evaluate.eval(it, scope).json() }
                        val reply = effect(op["effect"]?.string ?: return false, args) ?: return false
                        if (read() == null) return false
                        result = if (reply["status"]?.string == null || (reply["status"]?.string == "success" &&
                            op["resultType"]?.invalidPath(reply["data"], "data") != null))
                            Val.of(outcome("unknown")) else Val.of(reply)
                    }
                    op["value"] != null -> result = Evaluate.eval(op["value"], scope)
                    else -> {
                        val (slot, next) = Evaluate.assign(op, scope, null) ?: return false
                        write(slot, next)
                    }
                }
                op["let"]?.string?.let { locals.add(it to result) }
            }
            locals.subList(depth, locals.size).clear()
            return true
        }
        block(steps)
    }
}
