package dev.perk.core

/**
 * A JSON value. Documents, data and the test vectors are all read into this.
 *
 * The parser is written out here so the core has no dependency and runs the
 * same on a JVM and on Android. A number is read as the nearest double.
 */
sealed class Json {
    object Null : Json() {
        override fun toString() = "null"
    }

    data class Bool(val value: Boolean) : Json()

    data class Num(val value: Double) : Json()

    data class Str(val value: String) : Json()

    data class Arr(val items: List<Json>) : Json()

    /** Fields keep the order they were written in. */
    data class Obj(val fields: Map<String, Json>) : Json()

    /** A field of an object. Anything else, or a missing field, is `null`. */
    operator fun get(key: String): Json? = (this as? Obj)?.fields?.get(key)

    val string: String? get() = (this as? Str)?.value
    val number: Double? get() = (this as? Num)?.value
    val bool: Boolean? get() = (this as? Bool)?.value
    val array: List<Json>? get() = (this as? Arr)?.items
    val obj: Map<String, Json>? get() = (this as? Obj)?.fields
    val isNull: Boolean get() = this is Null

    class ParseError(message: String) : Exception(message)

    companion object {
        fun parse(text: String, flat: Boolean = false): Json {
            val p = Parser(text, flat)
            p.skipSpace()
            val value = p.value()
            p.skipSpace()
            if (p.i != text.length) throw p.fail("unexpected text after the value")
            return value
        }
    }

    private class Parser(val s: String, val flat: Boolean) {
        var i = 0

        fun fail(what: String) = ParseError("invalid JSON at character $i: $what")

        fun skipSpace() {
            while (i < s.length && (s[i] == ' ' || s[i] == '\n' || s[i] == '\r' || s[i] == '\t')) i++
        }

        fun literal(word: String, value: Json): Json {
            if (!s.startsWith(word, i)) throw fail("expected `$word`")
            i += word.length
            return value
        }

        fun value(nested: Boolean = false): Json {
            if (i >= s.length) throw fail("unexpected end")
            if (flat && (s[i] == '[' || nested && s[i] == '{')) throw fail("expected a scalar")
            return when (s[i]) {
                '{' -> {
                    i++
                    val out = LinkedHashMap<String, Json>()
                    skipSpace()
                    if (i < s.length && s[i] == '}') {
                        i++
                        return Obj(out)
                    }
                    while (true) {
                        skipSpace()
                        if (i >= s.length || s[i] != '"') throw fail("expected a field name")
                        val key = string()
                        skipSpace()
                        if (i >= s.length || s[i] != ':') throw fail("expected `:`")
                        i++
                        skipSpace()
                        if (flat && key in out) throw fail("duplicate field")
                        out[key] = value(true)
                        skipSpace()
                        if (i >= s.length) throw fail("unclosed object")
                        when (s[i]) {
                            ',' -> i++
                            '}' -> {
                                i++
                                return Obj(out)
                            }
                            else -> throw fail("expected `,` or `}`")
                        }
                    }
                    @Suppress("UNREACHABLE_CODE")
                    Null
                }
                '[' -> {
                    i++
                    val out = ArrayList<Json>()
                    skipSpace()
                    if (i < s.length && s[i] == ']') {
                        i++
                        return Arr(out)
                    }
                    while (true) {
                        skipSpace()
                        out.add(value())
                        skipSpace()
                        if (i >= s.length) throw fail("unclosed array")
                        when (s[i]) {
                            ',' -> i++
                            ']' -> {
                                i++
                                return Arr(out)
                            }
                            else -> throw fail("expected `,` or `]`")
                        }
                    }
                    @Suppress("UNREACHABLE_CODE")
                    Null
                }
                '"' -> Str(string())
                't' -> literal("true", Bool(true))
                'f' -> literal("false", Bool(false))
                'n' -> literal("null", Null)
                else -> number()
            }
        }

        fun number(): Json {
            val start = i
            while (i < s.length && (s[i] in '0'..'9' || s[i] == '-' || s[i] == '+' || s[i] == '.' || s[i] == 'e' || s[i] == 'E')) i++
            val text = s.substring(start, i)
            if (flat && !text.matches(Regex("""-?(0|[1-9][0-9]*)([.][0-9]+)?([eE][+-]?[0-9]+)?"""))) throw fail("bad number")
            val n = text.toDoubleOrNull() ?: throw fail("expected a value")
            return Num(n)
        }

        fun string(): String {
            i++
            val out = StringBuilder()
            while (true) {
                if (i >= s.length) throw fail("unclosed string")
                val c = s[i++]
                if (flat && c.code < 32) throw fail("unescaped control character")
                if (c == '"') return out.toString()
                if (c != '\\') {
                    out.append(c)
                    continue
                }
                if (i >= s.length) throw fail("unclosed string")
                when (val e = s[i++]) {
                    'n' -> out.append('\n')
                    't' -> out.append('\t')
                    'r' -> out.append('\r')
                    'b' -> out.append('\b')
                    'f' -> out.append('\u000C')
                    'u' -> {
                        if (i + 4 > s.length) throw fail("bad \\u escape")
                        val code = s.substring(i, i + 4).toIntOrNull(16) ?: throw fail("bad \\u escape")
                        i += 4
                        out.append(code.toChar())
                    }
                    else -> {
                        if (flat && e !in listOf('"', '/', '\\')) throw fail("invalid escape")
                        out.append(e)
                    }
                }
            }
        }
    }
}

internal fun Val.json(): Json = when (this) {
    Val.Null, Val.Undefined -> Json.Null
    is Val.Num -> Json.Num(value)
    is Val.Str -> Json.Str(value)
    is Val.Bool -> Json.Bool(value)
    is Val.Arr -> Json.Arr(items.map { it.json() })
    is Val.Obj -> Json.Obj(fields.mapValues { it.value.json() })
}

fun Json.encoded(): String = when (this) {
    Json.Null -> "null"
    is Json.Bool -> value.toString()
    is Json.Num -> { require(value.isFinite()); value.toString() }
    is Json.Str -> buildString {
        append('"')
        for (c in value) when {
            c == '"' || c == '\\' -> append('\\').append(c)
            c.code < 32 || c.isSurrogate() -> append("\\u").append(c.code.toString(16).padStart(4, '0'))
            else -> append(c)
        }
        append('"')
    }
    is Json.Arr -> items.joinToString(",", "[", "]") { it.encoded() }
    is Json.Obj -> fields.entries.joinToString(",", "{", "}") { Json.Str(it.key).encoded() + ":" + it.value.encoded() }
}

internal fun Json.invalidPath(value: Json?, path: String): String? {
    when (this) {
        is Json.Str -> return when (this.value) {
            "string" -> if (value?.string != null) null else path
            "number" -> if (value?.number?.isFinite() == true) null else path
            "boolean" -> if (value?.bool != null) null else path
            else -> path
        }
        is Json.Arr -> {
            val item = items.singleOrNull() ?: return path
            for ((index, v) in (value?.array ?: return path).withIndex()) {
                item.invalidPath(v, "$path[$index]")?.let { return it }
            }
        }
        is Json.Obj -> {
            val record = value?.obj ?: return path
            for ((name, type) in fields) type.invalidPath(record[name], "$path.$name")?.let { return it }
            if (record.size != fields.size) return path
        }
        else -> return path
    }
    return null
}
