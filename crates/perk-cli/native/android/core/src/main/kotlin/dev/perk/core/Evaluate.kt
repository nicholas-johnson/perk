package dev.perk.core

/**
 * The names an expression can read.
 *
 * A path's first name is looked up in [bindings], innermost first: an
 * `{#each}` item and index, a `<DataSource let:…>` binding, and the value an
 * event passes to its handler. Then the route's parameters, then `$state`.
 * A name found nowhere is `undefined`.
 */
class Scope(
    val state: Map<String, Val>,
    val params: Map<String, String>,
    val bindings: List<Pair<String, Val>> = emptyList(),
) {
    fun slot(name: String) = bindings.lastOrNull { it.first == "@$name" }?.second?.text ?: name

    fun instance(name: String): String {
        val depth = name.substringAfter('#', "").toIntOrNull() ?: return name
        return name.substringBefore('#') + bindings.filter { it.first == "#" }.take(depth).joinToString("") { "[" + it.second.text + "]" }
    }

    fun lookup(name: String): Val {
        bindings.lastOrNull { it.first == name }?.let { return it.second }
        params[name]?.let { return Val.Str(it) }
        return state[slot(name)] ?: state[name] ?: Val.Undefined
    }
}

object Evaluate {
    /** Evaluates one expression from a document. */
    fun eval(expr: Json?, scope: Scope): Val {
        val e = expr as? Json.Obj ?: return Val.Undefined
        e["lit"]?.string?.let { return Val.Str(it) }
        e["num"]?.number?.let { return Val.Num(it) }
        e["bool"]?.bool?.let { return Val.Bool(it) }
        if (e["null"] != null) return Val.Null
        e["list"]?.array?.let { items -> return Val.Arr(items.map { eval(it, scope) }) }
        e["obj"]?.array?.let { fields ->
            val out = LinkedHashMap<String, Val>()
            for (field in fields) out[field["key"]?.string ?: ""] = eval(field["value"], scope)
            return Val.Obj(out)
        }
        e["not"]?.let { return Val.Bool(!eval(it, scope).truthy) }
        e["test"]?.let { return eval(e[if (eval(it, scope).truthy) "yes" else "no"], scope) }
        e["op"]?.string?.let { op ->
            val a = eval(e["left"], scope)
            fun rhs() = eval(e["right"], scope)
            when (op) {
                "??" -> return if (a === Val.Null || a === Val.Undefined) rhs() else a
                "&&" -> return if (a.truthy) rhs() else a
                "||" -> return if (a.truthy) a else rhs()
                "abs" -> return Val.Num(kotlin.math.abs(a.number))
                "floor" -> return Val.Num(kotlin.math.floor(a.number))
                "ceil" -> return Val.Num(kotlin.math.ceil(a.number))
                "trunc" -> return Val.Num(kotlin.math.truncate(a.number))
                "round" -> {
                    val x = a.number
                    // JS rounds ties toward positive infinity. Keep the sign of zero.
                    return Val.Num(if (kotlin.math.abs(x % 1.0) == 0.5) kotlin.math.ceil(x) else kotlin.math.round(x))
                }
                "min" -> return Val.Num(kotlin.math.min(a.number, rhs().number))
                "max" -> return Val.Num(kotlin.math.max(a.number, rhs().number))
                "includes" -> {
                    val needle = rhs()
                    return Val.Bool(a is Val.Arr && a.items.any {
                        Val.strictEquals(it, needle) ||
                            (it is Val.Num && needle is Val.Num && it.value.isNaN() && needle.value.isNaN())
                    })
                }
                "+" -> return Val.add(a, rhs())
                "-" -> return Val.Num(a.number - rhs().number)
                "*" -> return Val.Num(a.number * rhs().number)
                "/" -> return Val.Num(a.number / rhs().number)
                "%" -> return Val.Num(a.number % rhs().number)
            }
            val b = rhs()
            val order = Val.compare(a, b)
            return Val.Bool(
                when (op) {
                    "===" -> Val.strictEquals(a, b)
                    "!==" -> !Val.strictEquals(a, b)
                    "<" -> order == Val.Order.LESS
                    "<=" -> order != null && order != Val.Order.GREATER
                    ">" -> order == Val.Order.GREATER
                    ">=" -> order != null && order != Val.Order.LESS
                    else -> false
                },
            )
        }
        e["path"]?.array?.let { path ->
            val names = path.mapNotNull { it.string }
            if (names.isEmpty()) return Val.Undefined
            var v = scope.lookup(names[0])
            for (seg in names.drop(1)) {
                val useLength = seg == "length" && (e["optional"] == null || v is Val.Arr || v is Val.Str)
                v = if (useLength) Val.Num(v.length.toDouble()) else v.get(seg)
            }
            return v
        }
        return Val.Undefined
    }

    /**
     * What a handler leaves in the `$state` it assigns.
     *
     * [handler] is `{"set","op","expr","param"}` from a document. [value] is
     * what the event passes: the text of a `<TextField>`, and nothing for a
     * press.
     */
    fun assign(handler: Json, scope: Scope, value: String?): Pair<String, Val>? {
        val name = handler["set"]?.string ?: return null
        val op = handler["op"]?.string ?: return null
        val current = scope.lookup(name)
        val param = handler["param"]?.string
        val inner = if (param != null && value != null) {
            val schema = handler["inputType"]
            val input = if (schema != null && schema.string == null) {
                val json = runCatching { Json.parse(value) }.getOrNull() ?: return null
                if (schema.invalidPath(json, "") != null) return null
                Val.of(json)
            } else when (schema?.string) {
                "number" -> Val.Num(value.toDoubleOrNull()?.takeIf { it.isFinite() } ?: return null)
                "boolean" -> Val.Bool(value.toBooleanStrictOrNull() ?: return null)
                "string", null -> Val.Str(value)
                else -> return null
            }
            Scope(scope.state, scope.params, scope.bindings + (param to input))
        } else scope
        fun rhs() = eval(handler["expr"], inner)
        handler["field"]?.string?.let { field ->
            return assignRow(handler, inner, scope.slot(name), field, ::rhs)
        }
        val next = when (op) {
            "=" -> rhs()
            "+=" -> Val.add(current, rhs())
            "-=" -> Val.Num(current.number - rhs().number)
            "*=" -> Val.Num(current.number * rhs().number)
            "/=" -> Val.Num(current.number / rhs().number)
            "++" -> Val.Num(current.number + 1)
            "--" -> Val.Num(current.number - 1)
            else -> return null
        }
        return scope.slot(name) to next
    }

    /** Writes one non-key field of the keyed `$state` row named by `keyValue`. */
    private fun assignRow(handler: Json, scope: Scope, name: String, field: String, rhs: () -> Val): Pair<String, Val>? {
        val key = handler["key"]?.string ?: return null
        val wanted = eval(handler["keyValue"], scope).text
        if (wanted.isEmpty()) return null
        val items = (scope.lookup(handler["set"]?.string ?: name) as? Val.Arr)?.items?.toMutableList() ?: return null
        var found: Int? = null
        items.forEachIndexed { i, item ->
            if (item.get(key).text == wanted) {
                if (found != null) return null
                found = i
            }
        }
        val i = found ?: return null
        val fields = (items[i] as? Val.Obj)?.fields?.toMutableMap() ?: return null
        val current = items[i].get(field)
        val next = when (handler["op"]?.string) {
            "=" -> rhs()
            "+=" -> Val.add(current, rhs())
            "-=" -> Val.Num(current.number - rhs().number)
            "*=" -> Val.Num(current.number * rhs().number)
            "/=" -> Val.Num(current.number / rhs().number)
            else -> return null
        }
        fields[field] = next
        items[i] = Val.Obj(fields)
        return name to Val.Arr(items)
    }
}
