package dev.perk.core

import java.io.File
import kotlin.test.*

class WebPolicyTest {
    private val origin = "https://example.com"
    private fun WebBridge.incoming(raw: String) = accept(raw, true, origin, origin)
    private fun active(receive: String = "label:string", instance: String = "nonce"): WebBridge {
        val bridge = WebBridge(WebPolicy.declarations(receive), instance)
        val ready = bridge.begin()
        assertNull(bridge.accept(ready, false, origin, origin))
        assertNull(bridge.accept(ready, true, "https://other.example", origin))
        assertEquals("ready", bridge.incoming(ready)?.type)
        return bridge
    }

    @Test fun sharedMessages() {
        val file = File(System.getProperty("perk.vectors"), "webview.json")
        val cases = Json.parse(file.readText()).array!!
        assertTrue(cases.isNotEmpty())
        for (case in cases) {
            val bridge = active(case["receive"]!!.string!!, case["instance"]!!.string!!)
            assertEquals(case["accepted"]!!.bool, bridge.incoming(case["raw"]!!.string!!) != null, case["name"]!!.string)
        }
    }

    @Test fun onlyTheCurrentDocumentCanSendMessages() {
        val bridge = WebBridge(mapOf("label" to "string"), "nonce")
        val raw = """{"instance":"nonce","type":"label","version":1,"value":"🌐"}"""
        assertNull(bridge.incoming(raw))
        val handshake = bridge.begin()
        assertNull(bridge.incoming(raw))
        assertNotNull(bridge.incoming(handshake))
        assertNull(bridge.incoming(handshake))
        assertNull(bridge.accept(raw, false, origin, origin))
        assertNull(bridge.accept(raw, true, origin + ".invalid", origin))
        val limit = raw + " ".repeat(65536 - raw.toByteArray().size)
        assertEquals("🌐", bridge.incoming(limit)?.value)
        assertNull(bridge.incoming(limit + " "))
        assertNull(bridge.incoming("[".repeat(60000)))
        assertNull(bridge.incoming(raw.replace("🌐", "oops\n")))
        assertNull(bridge.incoming(raw.replace("1,", "01,")))
        assertNull(bridge.incoming(raw.replace("1,", "1,\"version\":1,")))
        bridge.close()
        assertNull(bridge.incoming(raw))
    }

    @Test fun wrongVersionClosesBridge() {
        val bridge = WebBridge(emptyMap())
        val ready = bridge.begin()
        assertNull(bridge.incoming(ready.replace(":1,", ":2,")))
        assertNull(bridge.incoming(ready))
        assertEquals(WebBridge.Phase.CLOSED, bridge.phase)
    }

    @Test fun backRequiresMatchingUnexpiredAcknowledgement() {
        val bridge = active()
        val late = bridge.back().replace("\"back\"", "\"dismiss\"")
        bridge.cancelBack()
        assertNull(bridge.incoming(late))
        val ack = bridge.back().replace("\"back\"", "\"dismiss\"")
        assertNull(bridge.incoming(late))
        assertEquals("dismiss", bridge.incoming(ack)?.type)
        assertNull(bridge.incoming(ack))
    }

    private fun widget(vararg attrs: Pair<String, String>) = ResolvedNode.Widget(
        "WebView", "0", (mapOf("id" to "panel", "policy" to "local", "asset" to "a/index.html") + attrs)
            .mapValues { Json.Str(it.value) }, emptyMap(), emptyList(), null, emptyList(),
    )

    @Test fun safeContentBoundaries() {
        assertEquals(origin, WebPolicy.origin("$origin/path?q=yes"))
        assertEquals("$origin:444", WebPolicy.origin("$origin:444/path"))
        assertNull(WebPolicy.origin("https://example.com@other.example/path"))
        assertNull(WebPolicy.origin("file:///secret"))
        assertNull(WebPolicy.origin("http://example.com"))
        assertNull(WebPolicy.origin("javascript:alert(1)"))
        assertTrue(WebPolicy.of(widget()).scripts)
        assertFails { WebPolicy.of(widget("asset" to "../screens.json")) }
        assertFails { WebPolicy.of(widget("asset" to "../private.html")) }
        assertFails { WebPolicy.of(widget("src" to origin)) }
        assertFails { WebPolicy.of(widget("policy" to "unknown")) }
    }

    @Test fun outboundValuesAreTypedAndEscaped() {
        val bridge = active()
        val raw = "a\n\\\"</script>"
        val w = widget("value-text" to raw, "value-size" to "16", "value-bad" to "NaN")
        fun value(name: String, type: String) = Json.parse(bridge.outgoing(w, name, type)!!, flat = true)["value"]
        assertEquals(Json.Str(raw), value("text", "string"))
        assertEquals(Json.Num(16.0), value("size", "number"))
        assertEquals(Json.Bool(false), value("flag", "boolean"))
        assertNull(bridge.outgoing(w, "bad", "number"))
        assertNull(bridge.outgoing(widget("value-text" to "é".repeat(2100000)), "text", "string"))
    }
}
