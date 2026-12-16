package dev.perk.core

import java.net.URI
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
            return WebPolicy(requireNotNull(w.attr("id")).also { require(it.isNotBlank()) },
                source, asset, policy != "restricted", external, receive, send, guard != null)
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
