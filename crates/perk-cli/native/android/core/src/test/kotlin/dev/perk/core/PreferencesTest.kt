package dev.perk.core

import java.io.File
import kotlin.test.*
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.*

@OptIn(ExperimentalCoroutinesApi::class)
class PreferencesTest {
    private fun read(name: String) = Json.parse(File(System.getProperty("perk.vectors"), name).readText())

    @Test fun sharedVectors() {
        val cases = read("preferences.json").array!!
        assertTrue(cases.isNotEmpty())
        for (case in cases) {
            val record = PreferenceRecord("")
            val retryable = case["retryable"]!!.bool!!
            for (step in case["steps"]!!.array!!) {
                when (val op = step["op"]!!.string!!) {
                    "edit" -> record.edit(step["id"]!!.string!!, step["value"]!!.string!!)
                    "begin" -> record.begin()
                    "ack", "fail" -> record.finish(step["id"]!!.string!!, op == "ack", retryable)
                    "restart" -> record.restart(retryable)
                    else -> fail(op)
                }
                val name = case["name"]!!.string
                assertEquals(step["local"]!!.string, record.local, name)
                assertEquals(step["pending"]!!.string, record.pending, name)
                assertEquals(step["active"]!!.string, record.active, name)
            }
        }
    }

    private val store = MemoryPreferences()
    private val server = FakeServer()
    private val tokens = MemoryTokenStore()
    private fun TestScope.launchApp(site: String = "https://app.test"): AppModel {
        val document = read("screens.json")["cases"]!!.array!!.first { it["name"]?.string == "preferences" }["document"]!!
        val manifest = Manifest(Json.Obj(mapOf("v" to Json.Num(1.0), "screens" to Json.Arr(listOf(
            Json.Obj(mapOf("path" to Json.Str("/"), "document" to document)),
        )))))
        val dispatcher = StandardTestDispatcher(testScheduler)
        return AppModel(AppConfig(site, "1"), manifest, tokens, server, dispatcher, dispatcher, store)
            .also { runCurrent() }
    }

    private val AppModel.front get() = view.value.stack.single()
    private fun AppModel.widget(name: String) =
        (front.view.value.resolved.tree.single() as ResolvedNode.Widget).children
            .filterIsInstance<ResolvedNode.Widget>().first { it.widget == name }
    private fun AppModel.edit(text: String) = front.send(widget("TextField").id, "input", text)

    @Test fun coalescesAndNeverNavigatesOrAcceptsCredentials() = runTest {
        val app = launchApp()
        val original = app.front
        server.answer = { 503 to "{}" }
        app.edit("one")
        app.edit("two")
        runCurrent()
        assertTrue(server.requests.isEmpty())
        advanceUntilIdle()
        assertEquals(4, server.requests.size)
        val request = server.requests.first()
        assertEquals("1", request.headers["Perk-Save"])
        assertEquals("https://app.test/save", request.url)
        assertTrue(request.body!!.decodeToString().startsWith("key=note&value=two&write_id="))
        assertTrue(request.body.decodeToString().endsWith("&scope=work"))
        assertContentEquals(request.body, server.requests.last().body)
        assertSame(original, app.front)
        assertNull(tokens.token)
        assertEquals("auto failed", (app.widget("Text").children.single() as ResolvedNode.Text).text)
        server.answer = { 200 to """{"type":"success"}""" }
        app.front.send(app.widget("Button").id, "click")
        advanceUntilIdle()
        assertEquals(5, server.requests.size)
        assertEquals("auto saved", (app.widget("Text").children.single() as ResolvedNode.Text).text)
        app.close()
    }

    @Test fun restoresOnlyForSameSiteAndIdentityAndReplaysNewestPending() = runTest {
        val first = launchApp()
        first.edit("older")
        first.edit("newest")
        first.close()
        tokens.token = "someone"
        val signedIn = launchApp()
        assertEquals("", signedIn.widget("TextField").attr("value"))
        signedIn.close()
        tokens.token = null
        val otherSite = launchApp("https://other.test")
        assertEquals("", otherSite.widget("TextField").attr("value"))
        otherSite.close()
        server.answer = { 200 to """{"type":"success"}""" }
        val restored = launchApp()
        assertEquals("newest", restored.widget("TextField").attr("value"))
        advanceUntilIdle()
        assertEquals(1, server.requests.size)
        restored.close()
        launchApp().close()
        assertEquals(1, server.requests.size)
    }

    @Test fun neverReplayTerminalValidationOrSessionChanges() = runTest {
        for ((status, body) in listOf(
            401 to "{}",
            422 to "{}",
            200 to "malformed",
            200 to """{"type":"success","token":"bad","redirect":"/elsewhere"}""",
        )) {
            server.requests.clear()
            server.answer = { status to body }
            val first = launchApp()
            first.edit("invalid $status $body")
            advanceUntilIdle()
            first.resume()
            advanceUntilIdle()
            first.close()
            val next = launchApp()
            advanceUntilIdle()
            assertNull(tokens.token)
            assertEquals("auto failed", (next.widget("Text").children.single() as ResolvedNode.Text).text)
            assertEquals(1, server.requests.size)
            server.answer = { 200 to """{"type":"success"}""" }
            next.front.send(next.widget("Button").id, "click")
            advanceUntilIdle()
            assertEquals(2, server.requests.size)
            assertContentEquals(server.requests.first().body, server.requests.last().body)
            next.close()
        }
    }

    @Test fun retryOnlyTransientResponsesAndTransportFailures() = runTest {
        for (status in listOf(0, 408, 429, 503)) {
            server.requests.clear()
            server.answer = { if (server.requests.size == 1) status to "{}" else 200 to """{"type":"success"}""" }
            val app = launchApp()
            app.edit("retry $status")
            advanceUntilIdle()
            assertEquals(2, server.requests.size)
            assertContentEquals(server.requests.first().body, server.requests.last().body)
            app.close()
        }
    }

    @Test fun exactAcknowledgmentAndStatusOnlyReachCurrentBinding() = runTest {
        val client = Client("https://app.test", "1", tokens, server, StandardTestDispatcher(testScheduler))
        val prefs = Preferences(client, store, this)
        val widget = ResolvedNode.Widget("Preference", "0", mapOf(
            "key" to Json.Str("draft"), "action" to Json.Str("/save"), "scope" to Json.Str("profile & 1"),
        ), emptyMap(), emptyList(), null, emptyList())
        val record = prefs.bind(widget)!!
        val events = mutableListOf<Pair<String, String>>()
        record.report = { name, value -> events.add(name to value) }
        val text = "newest & %\n🌍"
        server.answer = {
            if (server.requests.size == 1) record.edit(text)
            200 to """{"type":"success"}"""
        }
        record.edit("first")
        record.edit("other")
        record.edit("first")
        advanceUntilIdle()
        assertEquals(2, events.count { it.second == "queued" })
        assertEquals(listOf("saved" to text), events.filter { it.first == "saved" })
        assertTrue(server.requests.last().body!!.decodeToString().endsWith("&scope=profile+%26+1"))
        events.clear()
        record.edit("later")
        record.stop()
        advanceUntilIdle()
        assertTrue(events.isEmpty())
        assertEquals(2, server.requests.size)
        val local = prefs.bind(widget.copy(attrs = mapOf("key" to Json.Str("local"))))!!
        local.report = { name, value -> events.add(name to value) }
        local.edit("local")
        advanceUntilIdle()
        assertEquals(listOf("status" to "saved"), events)
    }

    @Test fun noReplayOnSessionChange() = runTest {
        val app = launchApp()
        app.edit("guest")
        tokens.token = "another"
        app.resume()
        advanceUntilIdle()
        assertTrue(server.requests.isEmpty())
        assertEquals("", app.widget("TextField").attr("value"))
        app.close()
    }
}
