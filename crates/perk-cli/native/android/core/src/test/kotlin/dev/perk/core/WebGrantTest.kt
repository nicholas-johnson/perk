package dev.perk.core

import java.io.ByteArrayOutputStream
import java.io.File
import java.net.URL
import java.security.cert.Certificate
import javax.net.ssl.HttpsURLConnection
import kotlin.test.*

class WebGrantTest {
    private val source = "https://example.org/view"
    private val endpoint = "https://example.org/launch"
    private val secret = "a234567890-BC_ef"
    private val valid = "__Host-perk-embed=opaque; HttpOnly; Secure; SameSite=Strict; Path=/"

    private fun panel(policy: String, src: String, exchange: String?, grant: String?): WebPolicy {
        val fields = buildMap {
            put("id", Json.Str("panel"))
            put("policy", Json.Str(policy))
            put("src", Json.Str(src))
            if (exchange != null) put("exchange", Json.Str(exchange))
            if (grant != null) put("grant", Json.Str(grant))
        }
        return WebPolicy.of(ResolvedNode.Widget("WebView", "0", fields, emptyMap(), emptyList(), null, emptyList()))
    }

    @Test fun sharedLaunchVectors() {
        val cases = Json.parse(File(System.getProperty("perk.vectors"), "grants.json").readText()).array!!
        assertTrue(cases.isNotEmpty())
        for (case in cases) {
            val accepted = runCatching {
                panel(case["policy"]!!.string!!, case["src"]!!.string!!, case["exchange"]!!.string, case["grant"]!!.string)
            }.isSuccess
            assertEquals(case["accepted"]!!.bool, accepted, case["name"]!!.string)
        }
    }

    @Test fun rotationChangesTheMountWithoutDisclosingTheSecret() {
        val original = panel("trusted", source, endpoint, secret)
        assertFalse(original.toString().contains(secret))
        assertEquals(original, panel("trusted", source, endpoint, secret))
        assertNotEquals(original, panel("trusted", source, endpoint, secret + "x"))
        assertFails { panel("trusted", source, endpoint, null) }
        assertFails { panel("trusted", source, null, secret) }
        assertFails { panel("restricted", source, endpoint, secret) }
        assertNull(panel("trusted", source, null, null).launch)
    }

    @Test fun strictPrivateCookie() {
        assertEquals(valid, WebGrant.cookie(listOf(valid)))
        assertNotNull(WebGrant.cookie(listOf(valid.replace("Strict", "Lax") + "; Max-Age=60")))
        assertNotNull(WebGrant.cookie(listOf("$valid; Expires=Wed, 01 Jan 2031 00:00:00 GMT"), java.time.Instant.EPOCH))
        assertNull(WebGrant.cookie(emptyList()))
        assertNull(WebGrant.cookie(listOf(valid, valid)))
        for (bad in listOf(
            valid.replace("opaque", ""), valid.replace("embed", "other"), valid.replace("Strict", "None"),
            valid.replace("; Secure", ""), valid.replace("; HttpOnly", ""), valid.replace("; Path=/", ""),
            "$valid; Domain=example.org", "$valid; Path=/other", "$valid; SameSite=None",
            "$valid; Max-Age=0", "$valid; Max-Age=-1", "$valid; Expires=Wed, 01 Jan 2020 00:00:00 GMT",
            "$valid; Expires=bad", "$valid\r\nSet-Cookie: extra=1", "$valid, extra=1",
        )) assertNull(WebGrant.cookie(listOf(bad)), bad)
    }

    private class Connection(url: URL, val status: Int, val cookies: List<String>) : HttpsURLConnection(url) {
        val body = ByteArrayOutputStream()
        var closed = false
        override fun connect() {}
        override fun disconnect() { closed = true }
        override fun usingProxy() = false
        override fun getCipherSuite() = "test"
        override fun getLocalCertificates() = emptyArray<Certificate>()
        override fun getServerCertificates() = emptyArray<Certificate>()
        override fun getResponseCode() = status
        override fun getHeaderFields() = mapOf("set-cookie" to cookies)
        override fun getOutputStream() = body
    }

    @Test fun noAppCredentialsOrRedirectsInExchange() {
        val grant = WebGrant.create(source, endpoint, secret)
        for (status in listOf(204, 301, 307, 401, 403, 500)) {
            lateinit var request: Connection
            val result = grant.exchange { request = Connection(it, status, listOf(valid)); request }
            assertEquals(if (status == 204) valid else null, result)
            assertEquals(endpoint, request.url.toString())
            assertEquals("POST", request.requestMethod)
            assertEquals("grant=$secret", request.body.toString("UTF-8"))
            assertNull(request.getRequestProperty("Authorization"))
            assertNull(request.getRequestProperty("Cookie"))
            assertFalse(request.instanceFollowRedirects)
            assertFalse(request.useCaches)
            assertTrue(request.closed)
        }
        assertNull(grant.exchange { Connection(it, 200, emptyList()) })
    }
}
