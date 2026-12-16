package dev.perk.core

import java.math.BigDecimal
import java.math.MathContext
import java.math.RoundingMode

/**
 * A template value. It follows JavaScript's rules for truthiness, equality,
 * comparison and text, which are the rules the Perk server renders with
 * (`crates/perk/src/js.rs`). The phone and the server must print the same
 * thing for the same data.
 */
sealed class Val {
    object Undefined : Val() {
        override fun toString() = "undefined"
    }

    object Null : Val() {
        override fun toString() = "null"
    }

    data class Bool(val value: Boolean) : Val()

    data class Num(val value: Double) : Val()

    data class Str(val value: String) : Val()

    data class Arr(val items: List<Val>) : Val()

    data class Obj(val fields: Map<String, Val>) : Val()

    /** JavaScript `Boolean(v)`. */
    val truthy: Boolean
        get() = when (this) {
            Undefined, Null -> false
            is Bool -> value
            is Num -> !(value == 0.0 || value.isNaN())
            is Str -> value.isNotEmpty()
            is Arr, is Obj -> true
        }

    /** A field of an object. Anything else, or a missing field, is `undefined`. */
    fun get(key: String): Val = (this as? Obj)?.fields?.get(key) ?: Undefined

    /**
     * `.length`: items in a list, fields in an object, UTF-16 code units in
     * a string, and 0 for anything else.
     */
    val length: Int
        get() = when (this) {
            is Arr -> items.size
            is Obj -> fields.size
            is Str -> value.length
            else -> 0
        }

    /** JavaScript `Number(v)`, for the cases a template can reach. */
    val number: Double
        get() = when (this) {
            Undefined, is Obj -> Double.NaN
            is Arr -> parseNumber(text)
            Null -> 0.0
            is Bool -> if (value) 1.0 else 0.0
            is Num -> value
            is Str -> parseNumber(value)
        }

    /** The text a template shows. `null` and `undefined` are empty. */
    val text: String
        get() = when (this) {
            Undefined, Null -> ""
            is Bool -> if (value) "true" else "false"
            is Num -> numberToString(value)
            is Str -> value
            is Arr -> items.joinToString(",") { it.text }
            is Obj -> "[object Object]"
        }

    /** JavaScript `String(v)`, which `+=` uses. `null` is `"null"` here. */
    val jsString: String
        get() = when (this) {
            Undefined -> "undefined"
            Null -> "null"
            is Arr -> items.joinToString(",") { if (it === Undefined || it === Null) "" else it.jsString }
            else -> text
        }

    enum class Order { LESS, EQUAL, GREATER }

    companion object {
        /** A value as a source's data arrives. */
        fun of(json: Json): Val = when (json) {
            Json.Null -> Null
            is Json.Bool -> Bool(json.value)
            is Json.Num -> Num(json.value)
            is Json.Str -> Str(json.value)
            is Json.Arr -> Arr(json.items.map { of(it) })
            is Json.Obj -> Obj(json.fields.mapValues { of(it.value) })
        }

        /** JavaScript `a === b`. Lists and objects are never equal. */
        fun strictEquals(a: Val, b: Val): Boolean = when {
            a === Undefined && b === Undefined -> true
            a === Null && b === Null -> true
            a is Bool && b is Bool -> a.value == b.value
            // `==` on two doubles: NaN equals nothing, and 0 equals -0.
            a is Num && b is Num -> a.value == b.value
            a is Str && b is Str -> a.value == b.value
            else -> false
        }

        /**
         * The comparison behind `<`, `<=`, `>` and `>=`. Two strings compare
         * by UTF-16 code unit. Anything else compares as numbers, and `null`
         * means one side is `NaN`, so every operator is false.
         */
        fun compare(a: Val, b: Val): Order? {
            if (a is Str && b is Str) {
                val c = a.value.compareTo(b.value)
                return if (c < 0) Order.LESS else if (c > 0) Order.GREATER else Order.EQUAL
            }
            val x = a.number
            val y = b.number
            if (x.isNaN() || y.isNaN()) return null
            return if (x < y) Order.LESS else if (x > y) Order.GREATER else Order.EQUAL
        }

        /**
         * JavaScript `a + b`: text if either side is a string, a list or an
         * object, and a number otherwise.
         */
        fun add(a: Val, b: Val): Val {
            fun stringy(v: Val) = v is Str || v is Arr || v is Obj
            return if (stringy(a) || stringy(b)) Str(a.jsString + b.jsString) else Num(a.number + b.number)
        }

        /** The characters Rust's `str::trim` removes: Unicode `White_Space`. */
        private fun isWhiteSpace(c: Char): Boolean = when (c.code) {
            in 0x09..0x0D, 0x20, 0x85, 0xA0, 0x1680, in 0x2000..0x200A, 0x2028, 0x2029, 0x202F, 0x205F, 0x3000 -> true
            else -> false
        }

        internal fun parseNumber(s: String): Double {
            var start = 0
            var end = s.length
            while (start < end && isWhiteSpace(s[start])) start++
            while (end > start && isWhiteSpace(s[end - 1])) end--
            val t = s.substring(start, end)
            if (t.isEmpty()) return 0.0
            if (t == "Infinity" || t == "+Infinity") return Double.POSITIVE_INFINITY
            if (t == "-Infinity") return Double.NEGATIVE_INFINITY

            // [+-] digits [. digits] [e [+-] digits], with a digit somewhere
            // in the first part. Java's own parser also takes `0x1p3` and
            // `1d`, so the shape is checked here first.
            var i = 0
            fun digit(at: Int) = at < t.length && t[at] in '0'..'9'
            if (i < t.length && (t[i] == '+' || t[i] == '-')) i++
            var digits = 0
            while (digit(i)) {
                i++
                digits++
            }
            if (i < t.length && t[i] == '.') {
                i++
                while (digit(i)) {
                    i++
                    digits++
                }
            }
            if (digits == 0) return Double.NaN
            if (i < t.length && (t[i] == 'e' || t[i] == 'E')) {
                i++
                if (i < t.length && (t[i] == '+' || t[i] == '-')) i++
                val from = i
                while (digit(i)) i++
                if (i == from) return Double.NaN
            }
            if (i != t.length) return Double.NaN
            return t.toDoubleOrNull() ?: Double.NaN
        }

        /**
         * The fewest decimal digits that read back as `n`, and where the
         * decimal point goes: the value is `0.digits × 10^point`.
         *
         * `Double.toString` is not used for this. Before JDK 19, and on
         * older Android versions, it can print more digits than are needed.
         */
        private fun shortest(n: Double): Pair<String, Int> {
            val exact = BigDecimal(n)
            for (precision in 1..17) {
                val down = exact.round(MathContext(precision, RoundingMode.FLOOR))
                val up = exact.round(MathContext(precision, RoundingMode.CEILING))
                val downFits = down.toString().toDouble() == n
                val upFits = up.toString().toDouble() == n
                if (!downFits && !upFits) continue
                val pick = when {
                    downFits && upFits -> {
                        // Both read back. Take the closer one, and the even
                        // one when they are equally close.
                        val c = exact.subtract(down).compareTo(up.subtract(exact))
                        if (c < 0) down else if (c > 0) up else if (down.unscaledValue().testBit(0)) up else down
                    }
                    downFits -> down
                    else -> up
                }
                val stripped = pick.stripTrailingZeros()
                val digits = stripped.unscaledValue().toString()
                return digits to (digits.length - stripped.scale())
            }
            val stripped = exact.round(MathContext(17, RoundingMode.HALF_EVEN)).stripTrailingZeros()
            val digits = stripped.unscaledValue().toString()
            return digits to (digits.length - stripped.scale())
        }

        /** JavaScript `Number.prototype.toString()`. */
        fun numberToString(n: Double): String {
            if (n.isNaN()) return "NaN"
            if (n.isInfinite()) return if (n > 0) "Infinity" else "-Infinity"
            if (n == 0.0) return "0"
            val (digits, point) = shortest(Math.abs(n))
            val k = digits.length
            val out = when {
                point in k..21 -> digits + "0".repeat(point - k)
                point in 1..21 -> digits.substring(0, point) + "." + digits.substring(point)
                point in -5..0 -> "0." + "0".repeat(-point) + digits
                else -> {
                    val e = point - 1
                    digits.substring(0, 1) + (if (k > 1) "." + digits.substring(1) else "") + "e" + (if (e < 0) "-" else "+") + Math.abs(e)
                }
            }
            return if (n < 0) "-$out" else out
        }
    }
}
