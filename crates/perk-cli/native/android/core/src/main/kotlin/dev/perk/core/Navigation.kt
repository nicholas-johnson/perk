package dev.perk.core

import java.net.URI
import java.net.URLDecoder
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64

data class Tab(val label: String, val path: String)

data class Navigation(
    val tabs: List<Tab> = emptyList(),
    val linkHosts: Set<String> = emptySet(),
    val authCallback: String? = null,
    val authStart: String? = null,
    val authFinish: String? = null,
    val pushAction: String? = null,
) {
    companion object {
        fun of(json: Json): Navigation = Navigation(
            tabs = json["tabs"]?.array.orEmpty().map { Tab(requireNotNull(it["label"]?.string), requireNotNull(it["path"]?.string)) },
            linkHosts = json["link_hosts"]?.array.orEmpty().mapNotNull { it.string }.toSet(),
            authCallback = json["auth_callback"]?.string,
            authStart = json["auth_start"]?.string,
            authFinish = json["auth_finish"]?.string,
            pushAction = json["push_action"]?.string,
        )
    }

    /** Intent filters aid discovery. Every delivered URI is still untrusted. */
    fun classify(url: String): String {
        val uri = runCatching { URI(url) }.getOrNull() ?: return "reject"
        val path = uri.rawPath ?: return "reject"
        val host = uri.host ?: return "reject"
        if (uri.scheme != "https" || uri.rawAuthority != host || host.lowercase() != host ||
            !path.startsWith('/') || "//" in path || path.split('/').any { it == "." || it == ".." } ||
            Regex("%(?:2f|5c|2e|0[0-9a-f]|1[0-9a-f]|7f)", RegexOption.IGNORE_CASE).containsMatchIn(path)) return "reject"
        if (authCallback != null && host == URI(authCallback).host) {
            return if ("https://$host$path" == authCallback && uri.rawFragment == null) "callback" else "reject"
        }
        return if (host in linkHosts) "link" else "reject"
    }
}

/** One in-memory system authentication attempt. A cold callback has no verifier. */
internal class BrowserLogin(val source: ScreenSession, val created: Long = System.nanoTime()) {
    private val random = SecureRandom()
    private val encoder = Base64.getUrlEncoder().withoutPadding()
    private fun nonce() = encoder.encodeToString(ByteArray(32).also { random.nextBytes(it) })
    private val verifier = nonce()
    private val state = nonce()
    private val challenge = encoder.encodeToString(MessageDigest.getInstance("SHA-256").digest(verifier.toByteArray()))

    fun url(base: String) = "$base?state=$state&challenge=$challenge"

    fun finish(callback: String): List<Arg>? {
        if (System.nanoTime() - created > 600_000_000_000L) return null
        val pairs = URI(callback).rawQuery?.split('&')?.map {
            URLDecoder.decode(it.substringBefore('='), "UTF-8") to URLDecoder.decode(it.substringAfter('=', ""), "UTF-8")
        } ?: return null
        if (pairs.size != 2 || pairs.singleOrNull { it.first == "state" }?.second != state) return null
        val code = pairs.singleOrNull { it.first == "code" }?.second?.takeIf { it.isNotBlank() } ?: return null
        if (pairs.any { it.first == "error" }) return null
        return listOf(Arg("code", code), Arg("state", state), Arg("verifier", verifier))
    }
}
