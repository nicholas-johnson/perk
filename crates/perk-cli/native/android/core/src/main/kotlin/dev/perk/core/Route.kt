package dev.perk.core

/** One screen's route, as `screens.json` lists it. */
data class Route(
    /** `/blog/{slug}`, `/users/{id=int}`, `/docs/{*path}`. */
    val path: String,
    /** The dynamic segments' names, in path order. */
    val params: List<String> = emptyList(),
    /** The ones that may be absent. A missing one is `""`. */
    val optional: List<String> = emptyList(),
)

/** A name and a value, in order: a query string, a form, route parameters. */
data class Field(val name: String, val value: String)

/** Where an `href`, or the `redirect` an action answers with, leads. */
sealed class Target {
    /** A screen in the app. */
    data class Screen(
        /** Index into the route list. */
        val route: Int,
        /** The path as it was written, without a trailing slash. */
        val path: String,
        /** Every parameter of the route, percent-decoded. */
        val params: List<Field>,
        /** The query string, decoded, without the framework's `__` keys. */
        val query: List<Field>,
    ) : Target()

    /** A path on the app's server that has no screen. The browser opens it. */
    data class Web(val url: String) : Target()

    /** Another site, or another scheme such as `mailto:`. */
    data class External(val url: String) : Target()

    /** Nothing to follow: an empty link, a `#fragment`, or a relative path. */
    object None : Target()
}

/**
 * Route matching and the URLs a screen loads its data from.
 *
 * Everything here works on UTF-8 bytes, as the server does.
 */
object Routes {
    private const val SLASH = '/'.code.toByte()
    private const val QUESTION = '?'.code.toByte()
    private const val HASH = '#'.code.toByte()

    private fun bytes(s: String): ByteArray = s.toByteArray(Charsets.UTF_8)

    private fun hex(b: Byte): Int? = when (b.toInt().toChar()) {
        in '0'..'9' -> b - '0'.code
        in 'A'..'F' -> b - 'A'.code + 10
        in 'a'..'f' -> b - 'a'.code + 10
        else -> null
    }

    /**
     * Bytes as text. A byte sequence that is not UTF-8 becomes U+FFFD, one
     * for each longest run that could have started a character, which is
     * what Rust's `from_utf8_lossy` and Swift's `String(decoding:)` do.
     * `String(bytes)` is not used because its count of U+FFFD has differed
     * between Java versions.
     */
    internal fun utf8(b: ByteArray): String {
        val out = StringBuilder(b.size)
        var i = 0
        while (i < b.size) {
            val first = b[i].toInt() and 0xFF
            if (first < 0x80) {
                out.append(first.toChar())
                i++
                continue
            }
            // The length of the sequence, and the range its second byte must be in.
            val need: Int
            var low = 0x80
            var high = 0xBF
            when (first) {
                in 0xC2..0xDF -> need = 1
                0xE0 -> { need = 2; low = 0xA0 }
                in 0xE1..0xEC, 0xEE, 0xEF -> need = 2
                0xED -> { need = 2; high = 0x9F }
                0xF0 -> { need = 3; low = 0x90 }
                in 0xF1..0xF3 -> need = 3
                0xF4 -> { need = 3; high = 0x8F }
                else -> {
                    out.append('\uFFFD')
                    i++
                    continue
                }
            }
            var code = first and (0x3F shr need)
            var taken = 0
            var j = i + 1
            while (taken < need && j < b.size) {
                val next = b[j].toInt() and 0xFF
                val ok = if (taken == 0) next in low..high else next in 0x80..0xBF
                if (!ok) break
                code = (code shl 6) or (next and 0x3F)
                taken++
                j++
            }
            if (taken == need) out.appendCodePoint(code) else out.append('\uFFFD')
            i = j
        }
        return out.toString()
    }

    private fun percentDecode(b: ByteArray): String {
        val out = java.io.ByteArrayOutputStream(b.size)
        var i = 0
        while (i < b.size) {
            val hi = if (b[i] == '%'.code.toByte() && i + 2 < b.size) hex(b[i + 1]) else null
            val lo = if (hi != null) hex(b[i + 2]) else null
            if (hi != null && lo != null) {
                out.write(hi * 16 + lo)
                i += 3
            } else {
                out.write(b[i].toInt())
                i++
            }
        }
        return utf8(out.toByteArray())
    }

    /**
     * Decodes `%XX`. A `%` that does not start two hex digits stays as it
     * is, and bytes that are not UTF-8 become U+FFFD.
     */
    fun percentDecode(s: String): String = percentDecode(bytes(s))

    /** Splits on one byte, keeping empty pieces. */
    private fun split(b: ByteArray, separator: Byte): List<ByteArray> {
        val out = ArrayList<ByteArray>()
        var start = 0
        for (i in b.indices) {
            if (b[i] == separator) {
                out.add(b.copyOfRange(start, i))
                start = i + 1
            }
        }
        out.add(b.copyOfRange(start, b.size))
        return out
    }

    /** The bytes before and after the first [separator]. */
    private fun splitOnce(b: ByteArray, separator: Byte): Pair<ByteArray, ByteArray>? {
        val at = b.indexOf(separator)
        if (at < 0) return null
        return b.copyOfRange(0, at) to b.copyOfRange(at + 1, b.size)
    }

    private fun parseQuery(raw: ByteArray): List<Field> {
        val query = if (raw.isNotEmpty() && raw[0] == QUESTION) raw.copyOfRange(1, raw.size) else raw
        fun decode(b: ByteArray) = percentDecode(ByteArray(b.size) { if (b[it] == '+'.code.toByte()) ' '.code.toByte() else b[it] })
        return split(query, '&'.code.toByte()).filter { it.isNotEmpty() }.map { piece ->
            val pair = splitOnce(piece, '='.code.toByte())
            if (pair != null) Field(decode(pair.first), decode(pair.second)) else Field(decode(piece), "")
        }
    }

    /** A query string as pairs: `a=1&b=two+words`. A `+` is a space. */
    fun parseQuery(raw: String): List<Field> = parseQuery(bytes(raw))

    /**
     * Pairs as `application/x-www-form-urlencoded`, the way a browser's
     * `URLSearchParams` writes them: letters, digits and `*-._` stay, a
     * space is `+`, and every other byte is `%XX` in capitals.
     */
    fun formEncode(pairs: List<Field>): String {
        val out = StringBuilder()
        fun part(s: String) {
            for (b in bytes(s)) {
                val c = (b.toInt() and 0xFF).toChar()
                when {
                    c in 'A'..'Z' || c in 'a'..'z' || c in '0'..'9' || c == '*' || c == '-' || c == '.' || c == '_' -> out.append(c)
                    c == ' ' -> out.append('+')
                    else -> out.append('%').append("0123456789ABCDEF"[c.code shr 4]).append("0123456789ABCDEF"[c.code and 15])
                }
            }
        }
        for ((i, pair) in pairs.withIndex()) {
            if (i > 0) out.append('&')
            part(pair.name)
            out.append('=')
            part(pair.value)
        }
        return out.toString()
    }

    /** The name inside `{name}`, or inside `{*name}` when [rest] is set. */
    private fun paramName(seg: String, rest: Boolean = false): String? {
        val open = if (rest) "{*" else "{"
        if (seg.length <= open.length || !seg.startsWith(open) || !seg.endsWith("}")) return null
        return seg.substring(open.length, seg.length - 1)
    }

    /** Every path a route answers: an optional segment may be left out. */
    private fun expand(route: Route): List<List<String>> {
        if (route.optional.size > 8) return emptyList()
        val segs = route.path.split('/').filter { it.isNotEmpty() }
        val out = ArrayList<List<String>>()
        for (mask in 0 until (1 shl route.optional.size)) {
            val kept = segs.filter { seg ->
                val i = paramName(seg)?.substringBefore('=')?.let { route.optional.indexOf(it) } ?: -1
                i < 0 || mask and (1 shl i) != 0
            }
            if (kept !in out) out.add(kept)
        }
        return out
    }

    private fun accepts(kind: String, value: String): Boolean = when (kind) {
        "int" -> value.all { it in '0'..'9' }
        "alpha" -> value.all { it in 'a'..'z' || it in 'A'..'Z' }
        "uuid" -> value.length == 36 && value.indices.all { i ->
            val c = value[i]
            when (i) {
                8, 13, 18, 23 -> c == '-'
                else -> c in '0'..'9' || c in 'a'..'f' || c in 'A'..'F'
            }
        }
        else -> false
    }

    /** Smaller ranks win: literal, matched, plain, matched optional, optional, rest. */
    private fun match(pattern: List<String>, segs: List<String>, optional: List<String>): Pair<List<Int>, List<Field>>? {
        val rank = ArrayList<Int>()
        val found = ArrayList<Field>()
        for ((i, pat) in pattern.withIndex()) {
            val rest = paramName(pat, rest = true)
            if (rest != null) {
                // A rest parameter takes one or more trailing segments.
                if (i + 1 != pattern.size || segs.size <= i) return null
                rank.add(5)
                found.add(Field(rest, segs.subList(i, segs.size).joinToString("/")))
                return rank to found
            }
            if (i >= segs.size) return null
            val key = paramName(pat)
            if (key != null) {
                val name = key.substringBefore('=')
                val matched = '=' in key
                if (matched && !accepts(key.substringAfter('='), segs[i])) return null
                val base = if (name in optional) 3 else 1
                rank.add(if (matched) base else base + 1)
                found.add(Field(name, segs[i]))
            } else if (pat == segs[i]) {
                rank.add(0)
            } else {
                return null
            }
        }
        return if (segs.size == pattern.size) rank to found else null
    }

    private fun precedes(a: List<Int>, b: List<Int>): Boolean {
        for (i in 0 until minOf(a.size, b.size)) {
            if (a[i] != b[i]) return a[i] < b[i]
        }
        return a.size < b.size
    }

    private fun find(routes: List<Route>, path: ByteArray): Pair<Int, List<Field>>? {
        val trimmed = trimPath(path)
        if ((1 until trimmed.size).any { trimmed[it - 1] == SLASH && trimmed[it] == SLASH }) return null
        val segs = split(trimmed, SLASH).filter { it.isNotEmpty() }.map { percentDecode(it) }
        var best: Triple<List<Int>, Int, List<Field>>? = null
        for ((index, route) in routes.withIndex()) {
            for (pattern in expand(route)) {
                val (rank, found) = match(pattern, segs, route.optional) ?: continue
                val current = best
                if (current != null) {
                    if (rank == current.first) {
                        val previous = routes[current.second]
                        val omitted = route.params.size - found.size
                        val prior = previous.params.size - current.third.size
                        if (omitted > prior || (omitted == prior && route.path >= previous.path)) continue
                    } else if (!precedes(rank, current.first)) continue
                }
                best = Triple(rank, index, found)
            }
        }
        val (_, index, found) = best ?: return null
        // Every parameter of the route has a value. An optional one left out is "".
        return index to routes[index].params.map { name -> Field(name, found.firstOrNull { it.name == name }?.value ?: "") }
    }

    /**
     * The screen a path opens, with its parameters. Among several routes
     * that match, the most exact one wins, compared segment by segment from
     * the left; ties favor fewer omissions, then the lexical path.
     */
    fun find(routes: List<Route>, path: String): Pair<Int, List<Field>>? = find(routes, bytes(path))

    /** A path without its trailing slash. The root stays `/`. */
    private fun trimPath(path: ByteArray): ByteArray {
        var end = path.size
        while (end > 0 && path[end - 1] == SLASH) end--
        return if (end == 0) byteArrayOf(SLASH) else path.copyOfRange(0, end)
    }

    private fun hasScheme(href: ByteArray): Boolean {
        val scheme = splitOnce(href, ':'.code.toByte())?.first ?: return false
        if (scheme.isEmpty()) return false
        fun letter(b: Byte) = b.toInt().toChar().let { it in 'a'..'z' || it in 'A'..'Z' }
        fun digit(b: Byte) = b.toInt().toChar() in '0'..'9'
        return letter(scheme[0]) && scheme.drop(1).all { letter(it) || digit(it) || it == '+'.code.toByte() || it == '.'.code.toByte() || it == '-'.code.toByte() }
    }

    private fun isLayoutByte(b: Byte): Boolean = b.toInt() == 0x20 || b.toInt() == 0x09 || b.toInt() == 0x0A || b.toInt() == 0x0D || b.toInt() == 0x0C

    /** Where [href] leads from the screen at [current], which is that screen's path. */
    fun target(routes: List<Route>, current: String, href: String): Target {
        val raw = bytes(href)
        var start = 0
        var end = raw.size
        while (start < end && isLayoutByte(raw[start])) start++
        while (end > start && isLayoutByte(raw[end - 1])) end--
        var link = raw.copyOfRange(start, end)
        if (link.isEmpty() || link[0] == HASH) return Target.None
        // `?show=open` is this screen again, with another query.
        if (link[0] == QUESTION) {
            val here = bytes(current)
            val stop = here.indexOfFirst { it == QUESTION || it == HASH }.let { if (it < 0) here.size else it }
            link = trimPath(here.copyOfRange(0, stop)) + link
        }
        if (link.size >= 2 && link[0] == SLASH && link[1] == SLASH) return Target.External("https:" + utf8(link))
        if (link[0] == SLASH) {
            val withoutFragment = split(link, HASH)[0]
            val (rawPath, rawQuery) = splitOnce(withoutFragment, QUESTION) ?: (withoutFragment to ByteArray(0))
            val path = trimPath(rawPath)
            val (route, params) = find(routes, path) ?: return Target.Web(utf8(link))
            return Target.Screen(route, utf8(path), params, parseQuery(rawQuery).filter { !it.name.startsWith("__") })
        }
        return if (hasScheme(link)) Target.External(utf8(link)) else Target.None
    }

    /**
     * The URL a screen's data is read from, relative to the server.
     *
     * With no [source] it loads every `load="server"` source of the screen.
     * With one, it loads that `load="client"` source with its arguments,
     * which replace query keys of the same name. An argument that is `null`
     * removes its key, and the server then uses the `$state`'s initial value.
     */
    fun dataUrl(path: String, query: List<Field>, source: SourceRequest? = null): String {
        val trimmed = utf8(trimPath(bytes(path)))
        val pairs = query.filter { !it.name.startsWith("__") }.toMutableList()
        if (source != null) {
            for (arg in source.args) {
                pairs.removeAll { it.name == arg.name }
                if (arg.text != null) pairs.add(Field(arg.name, arg.text))
            }
        }
        pairs.add(Field("__client", "native"))
        if (source != null) pairs.add(Field("__only", source.name))
        return (if (trimmed == "/") "" else trimmed) + "/__data.json?" + formEncode(pairs)
    }
}
