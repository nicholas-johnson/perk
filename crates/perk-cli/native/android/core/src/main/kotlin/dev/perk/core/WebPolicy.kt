package dev.perk.core

import java.net.CookieHandler
import java.net.URI
import java.net.URL
import java.time.Instant
import java.time.ZonedDateTime
import java.time.format.DateTimeFormatter
import javax.net.ssl.HttpsURLConnection
import java.util.UUID

/** Immutable capabilities of one document. Changing values do not change identity. */
internal data class WebPolicy(
    val id: String,
    val source: String?,
    val asset: String?,
    val scripts: Boolean,
    val external: Set<String>,
    val receive: Map<String, String>,
    val send: Map<String, String>,
    val confirm: Boolean,
    val launch: WebGrant?,
) {
    val bridged get() = confirm || receive.isNotEmpty() || send.isNotEmpty()

    companion object {
        fun of(w: ResolvedNode.Widget): WebPolicy {
            val policy = w.attr("policy")
            val asset = w.attr("asset")
            val source = w.attr("src")
            require(policy in setOf("local", "trusted", "restricted"))
            if (policy == "local") {
                require(source == null && asset != null && asset.endsWith(".html"))
                require(asset.split('/').all { it.matches(Regex("[A-Za-z0-9._-]+")) && it != "." && it != ".." })
            } else {
                require(asset == null && source != null && origin(source) != null)
            }
            val external = w.attr("external")?.split(',')?.map {
                val uri = URI(it)
                require(uri.rawPath.isEmpty() && uri.rawQuery == null && uri.rawFragment == null)
                requireNotNull(origin(it))
            }?.toSet().orEmpty()
            val receive = declarations(w.attr("receive"))
            val send = declarations(w.attr("send"))
            val guard = w.attr("guard")
            require(guard == null || guard == "confirm")
            require(policy != "restricted" || receive.isEmpty() && send.isEmpty() && guard == null)
            val launch = if (w.has("grant") || w.has("exchange")) {
                require(policy == "trusted")
                WebGrant.create(requireNotNull(source), requireNotNull(w.attr("exchange")), requireNotNull(w.attr("grant")))
            } else null
            return WebPolicy(requireNotNull(w.attr("id")).also { require(it.isNotBlank()) },
                source, asset, policy != "restricted", external, receive, send, guard != null, launch)
        }

        fun origin(url: String): String? {
            val uri = runCatching { URI(url) }.getOrNull() ?: return null
            if (uri.scheme != "https" || uri.host.isNullOrEmpty() || uri.rawUserInfo != null ||
                uri.port == 0 || uri.port > 65535) return null
            return "https://" + uri.host + if (uri.port == -1 || uri.port == 443) "" else ":" + uri.port
        }

        fun declarations(raw: String?): Map<String, String> =
            buildMap {
                for (pair in raw?.split(',').orEmpty()) {
                    val name = pair.substringBefore(':')
                    val type = pair.substringAfter(':', "")
                    require(name.matches(Regex("[a-zA-Z][a-zA-Z0-9]{0,63}")) && name !in this)
                    require(name !in setOf("ready", "back", "dismiss", "status"))
                    require(type in setOf("string", "number", "boolean"))
                    put(name, type)
                }
            }
    }
}

internal data class WebEvent(val type: String, val value: String)

/** One handshake per main-frame load. A failed, replaced or closed view is terminal. */
internal class WebBridge(
    private val receive: Map<String, String>,
    val instance: String = UUID.randomUUID().toString(),
) {
    enum class Phase { LOADING, WAITING, READY, CLOSED }
    var phase = Phase.LOADING
        private set
    var request: String? = null
        private set

    fun close() {
        phase = Phase.CLOSED
        request = null
    }

    fun begin(): String {
        check(phase == Phase.LOADING)
        phase = Phase.WAITING
        return envelope("ready", "true")
    }

    fun back(): String {
        check(phase == Phase.READY)
        val id = UUID.randomUUID().toString()
        request = id
        return envelope("back", quote(id))
    }

    fun cancelBack() { request = null }

    fun accept(raw: String, main: Boolean, origin: String, expected: String): WebEvent? {
        if (!main || origin != expected || phase == Phase.CLOSED || phase == Phase.LOADING) return null
        if (raw.length > 65536 || raw.toByteArray().size > 65536) return null
        val json = try { Json.parse(raw, flat = true) } catch (_: Json.ParseError) { return null }
        if (json.obj?.size != 4 || json["instance"]?.string != instance) return null
        val type = json["type"]?.string ?: return null
        val value = json["value"] ?: return null
        if (json["version"]?.number != 1.0) {
            if (type == "ready" && phase == Phase.WAITING) close()
            return null
        }
        if (phase == Phase.WAITING) {
            if (type != "ready" || value.bool != true) return null
            phase = Phase.READY
            return WebEvent("ready", "true")
        }
        if (type == "dismiss") {
            val pending = request ?: return null
            if (value.string != pending) return null
            request = null
            return WebEvent(type, pending)
        }
        val text = when (receive[type]) {
            "string" -> value.string
            "boolean" -> value.bool?.toString()
            "number" -> value.number?.takeIf { it.isFinite() }?.let { Val.numberToString(it) }
            else -> null
        } ?: return null
        return WebEvent(type, text)
    }

    fun outgoing(w: ResolvedNode.Widget, name: String, type: String): String? {
        if (phase != Phase.READY) return null
        val attr = w.attrs["value-$name"]
        val text = attr?.string ?: attr?.bool?.toString()
        val literal = when (type) {
            "string" -> quote(text ?: return null)
            "number" -> text?.toDoubleOrNull()?.takeIf { it.isFinite() }?.toString() ?: return null
            "boolean" -> if (attr == null) "false" else text?.toBooleanStrictOrNull()?.toString() ?: return null
            else -> return null
        }
        return envelope(name, literal).takeIf { it.toByteArray().size <= 4 * 1024 * 1024 }
    }

    private fun envelope(name: String, literal: String) =
        """{"version":1,"instance":${quote(instance)},"type":${quote(name)},"value":$literal}"""

    private fun quote(text: String) = buildString {
        append('"')
        for (c in text) when {
            c == '"' || c == '\\' -> append('\\').append(c)
            c.code < 32 -> append("\\u").append(c.code.toString(16).padStart(4, '0'))
            else -> append(c)
        }
        append('"')
    }
}

/** One document capability. Its secret is never put into a URL or logged. */
internal class WebGrant private constructor(private val endpoint: URI, private val secret: String) {
    override fun equals(other: Any?) = other is WebGrant && endpoint == other.endpoint && secret == other.secret
    override fun hashCode() = endpoint.hashCode() * 31 + secret.hashCode()
    override fun toString() = "WebGrant(redacted)"

    companion object {
        fun create(source: String, exchange: String, grant: String): WebGrant {
            require(grant.matches(Regex("[A-Za-z0-9_-]{16,512}")))
            val origin = requireNotNull(WebPolicy.origin(source))
            require(WebPolicy.origin(exchange) == origin)
            val endpoint = URI(exchange)
            require(endpoint.rawPath.startsWith('/') && endpoint.rawQuery == null && endpoint.rawFragment == null)
            return WebGrant(endpoint, grant)
        }

        /** Reject ambiguous responses. Only the single validated cookie enters the profile. */
        fun cookie(values: List<String>, now: Instant = Instant.now()): String? {
            val raw = values.singleOrNull() ?: return null
            if (raw.length > 4096 || raw.any { it.code !in 32..126 }) return null
            val parts = raw.split(';').map(String::trim)
            val pair = parts.first()
            if (!pair.startsWith("__Host-perk-embed=")) return null
            val value = pair.substringAfter('=')
            if (value.isEmpty() || value.any { it in " ,\"\\" }) return null
            val seen = mutableSetOf<String>()
            for (attr in parts.drop(1)) {
                val key = attr.substringBefore('=').lowercase()
                if (!seen.add(key)) return null
                val arg = attr.substringAfter('=', "")
                when (key) {
                    "secure", "httponly" -> if ('=' in attr) return null
                    "path" -> if (arg != "/") return null
                    "samesite" -> if (arg.lowercase() !in setOf("lax", "strict")) return null
                    "max-age" -> if ((arg.toLongOrNull() ?: return null) <= 0 || !arg.all { it in '0'..'9' }) return null
                    "expires" -> {
                        val expiry = runCatching { ZonedDateTime.parse(arg, DateTimeFormatter.RFC_1123_DATE_TIME).toInstant() }.getOrNull()
                        if (expiry == null || !expiry.isAfter(now)) return null
                    }
                    else -> return null
                }
            }
            return raw.takeIf { seen.containsAll(listOf("secure", "httponly", "path", "samesite")) }
        }
    }

    /** A separate native request, independent of both the app client and the browser.
     * Refuse a process cookie handler rather than reading or mutating a shared jar.
     * Fixed-length streaming also disables automatic authentication/redirect retries. */
    fun exchange(connect: (URL) -> HttpsURLConnection = { it.openConnection() as HttpsURLConnection }): String? {
        if (CookieHandler.getDefault() != null) return null
        val connection = connect(endpoint.toURL())
        return try {
            connection.instanceFollowRedirects = false
            connection.useCaches = false
            connection.connectTimeout = 10000
            connection.readTimeout = 10000
            connection.requestMethod = "POST"
            connection.doOutput = true
            connection.setRequestProperty("Content-Type", "application/x-www-form-urlencoded")
            val body = Routes.formEncode(listOf(Field("grant", secret))).toByteArray()
            connection.setFixedLengthStreamingMode(body.size)
            connection.outputStream.use { it.write(body) }
            if (connection.responseCode !in 200..299 || connection.url.toURI() != endpoint) return null
            cookie(connection.headerFields.entries.filter { it.key.equals("Set-Cookie", ignoreCase = true) }.flatMap { it.value })
        } finally {
            connection.disconnect()
        }
    }
}
