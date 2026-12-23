package dev.perk.core

import java.io.File
import java.net.URI
import java.security.MessageDigest
import java.util.Base64
import kotlin.test.*
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.*

@OptIn(ExperimentalCoroutinesApi::class)
class NavigationTest {
    private fun read(name: String) = Json.parse(File(System.getProperty("perk.vectors"), name).readText())

    @Test fun classifyDeliveredViews() {
        val cases = read("delivery.json").array!!
        assertTrue(cases.isNotEmpty())
        for (case in cases) {
            val url = case["url"]!!.string!!
            assertEquals(case["kind"]!!.string, Navigation.of(case).classify(url), url)
        }
    }

    private val server = FakeServer()
    private val config = AppConfig.of(Json.parse("""
        {"server":"https://app.example","link_hosts":["link.example"],
         "auth_callback":"https://auth.example/callback","auth_start":"/authorize","auth_finish":"/exchange",
         "tabs":[{"label":"First","path":"/"},{"label":"Second","path":"/other"}],"push_action":"/device"}
    """))

    private fun TestScope.launchApp(settings: AppConfig = config, store: PreferenceStore = MemoryPreferences()): AppModel {
        val cases = read("screens.json")["cases"]!!.array!!
        val routes = listOf("/", "/other", "/detail", "/login", "/protected").map { route ->
            val name = if (route == "/protected") "todos" else "counter"
            val document = cases.first { it["name"]?.string == name }["document"]!!
            Json.Obj(mapOf("path" to Json.Str(route), "document" to document))
        }
        val manifest = Manifest(Json.Obj(mapOf("v" to Json.Num(1.0), "screens" to Json.Arr(routes))))
        val dispatcher = StandardTestDispatcher(testScheduler)
        return AppModel(settings, manifest, MemoryTokenStore(), server, dispatcher, dispatcher, store).also { runCurrent() }
    }

    private val AppModel.front get() = view.value.stack.last()

    @Test fun tabStacksAndVerifiedDestinations() = runTest {
        val app = launchApp()
        var browser = ""
        app.openBrowser = { browser = it }
        assertFalse(app.deliver("https://unknown.example/detail"))
        assertFalse(app.deliver("https://link.example/authorize"))
        assertFalse(app.deliver("https://link.example/exchange"))
        assertTrue(app.deliver("https://link.example/detail?id=1#paragraph-42"))
        val first = app.front
        assertEquals(listOf(Field("id", "1"), Field("fragment", "paragraph-42")), first.query)
        app.selectTab(1)
        assertEquals("/other", app.front.path)
        assertTrue(app.deliver("https://link.example/detail?id=2", notification = true))
        val second = app.front
        app.selectTab(0)
        assertSame(first, app.front)
        assertTrue(second.id in app.retainedIds())
        app.pop(1)
        assertEquals("/", app.front.path)
        app.selectTab(1)
        assertSame(second, app.front)
        app.pop(1)
        assertEquals("/other", app.front.path)
        assertTrue(app.deliver("https://link.example/elsewhere"))
        assertEquals("https://link.example/elsewhere", browser)
        app.close()
    }

    @Test fun browserStateIsSingleUseAndCannotBeDeliveredByPush() = runTest {
        val app = launchApp()
        var browser = ""
        app.openBrowser = { browser = it }
        server.answer = {
            when {
                it.method == "POST" -> 200 to """{"token":"fresh"}"""
                it.headers["Authorization"] == null -> 401 to "{}"
                else -> 200 to """{"s":{}}"""
            }
        }
        app.open("/protected?q=1", app.front)
        advanceUntilIdle()
        assertEquals("/login", app.front.path)
        app.open("/authorize", app.front)
        assertTrue(browser.startsWith("https://app.example/authorize?"))
        val query = URI(browser).query.split('&').associate { it.substringBefore('=') to it.substringAfter('=') }
        val state = query.getValue("state")
        val callback = "https://auth.example/callback?state=$state&code=ok"
        assertFalse(app.deliver(callback.replace(state, "invalid")))
        assertFalse(app.deliver("$callback&code=extra"))
        assertFalse(app.deliver(callback, notification = true))
        assertTrue(app.deliver(callback))
        assertFalse(app.deliver(callback))
        advanceUntilIdle()
        assertEquals("/protected", app.front.path)
        assertEquals("1", app.front.query.single().value)
        val request = server.requests.single { it.method == "POST" }
        assertEquals("https://app.example/exchange", request.url)
        val body = request.body!!.decodeToString()
        assertTrue(body.startsWith("code=ok&state=$state&verifier="))
        val verifier = body.substringAfter("verifier=")
        val challenge = Base64.getUrlEncoder().withoutPadding().encodeToString(MessageDigest.getInstance("SHA-256").digest(verifier.toByteArray()))
        assertEquals(challenge, query["challenge"])
        app.close()
    }

    @Test fun latePostAndLateGuardCannotRemoveANewerEditor() = runTest {
        val app = launchApp()
        val source = app.front
        server.answer = {
            app.open("/detail", source)
            200 to """{"redirect":"/other"}"""
        }
        app.post("/save", emptyList(), source)
        advanceUntilIdle()
        assertEquals("/detail", app.front.path)
        app.pop(1)
        advanceUntilIdle()
        var confirm: (() -> Unit)? = null
        source.confirmLeave = { confirm = it }
        server.answer = { 200 to """{"redirect":"/other"}""" }
        app.post("/save", emptyList(), source)
        source.confirmLeave = null
        app.open("/detail", source)
        assertNotNull(confirm).invoke()
        advanceUntilIdle()
        assertEquals("/detail", app.front.path)
        app.close()
    }

    @Test fun revokedContentDisappearsEvenWithNoLoginScreen() = runTest {
        val app = launchApp(AppConfig("https://app.example", "1", loginPath = "/absent"))
        app.client.tokens.token = "old"
        app.resume()
        server.answer = { 200 to """{"s":{}}""" }
        app.open("/protected", app.front)
        advanceUntilIdle()
        assertEquals(ScreenSession.Phase.Ready, app.front.view.value.phase)
        server.answer = { 401 to "{}" }
        app.resume()
        advanceUntilIdle()
        assertIs<ScreenSession.Phase.Failed>(app.front.view.value.phase)
        assertTrue(app.front.view.value.resolved.tree.isEmpty())
        assertNull(app.client.tokens.token)
        app.close()
    }

    @Test fun nonlocalActionsAreRejectedBeforeSendingAnyRequest() = runTest {
        val client = Client("https://app.test", "1", MemoryTokenStore("private"), server, StandardTestDispatcher(testScheduler))
        for (path in listOf("https://other.test", "//other.test", "/\\user", "/%2fother.test", "/%5cuser", "abc", "/#a", "/%00", "/a/../x")) {
            assertIs<Answer.Failed>(client.post(path, emptyList()))
            assertFalse(client.pushEvent(path, "denied", ""))
            assertEquals(Client.SaveResult.FAILED, client.savePreference(path, "key", "value", "id", "guest"))
            assertIs<Answer.Failed>(client.upload(path, emptyList(), "file", SelectedFile("name", "image/png", byteArrayOf())))
        }
        assertTrue(server.requests.isEmpty())
    }

    @Test fun staleRepliesNeverClearOrReplaceNewCredentials() = runTest {
        for (status in listOf(401, 200)) {
            val store = MemoryTokenStore("before")
            val client = Client("https://app.test", "1", store, server, StandardTestDispatcher(testScheduler))
            server.answer = {
                store.token = "after"
                status to """{"token":"wrong"}"""
            }
            assertIs<Answer.Failed>(client.post("/change", emptyList()))
            assertEquals("after", store.token)
        }
    }

    @Test fun switchingAccountsEvictsParkedScreens() = runTest {
        val app = launchApp()
        val initial = app.front
        app.selectTab(1)
        advanceUntilIdle()
        app.client.tokens.token = "different"
        app.resume()
        advanceUntilIdle()
        assertFalse(initial.id in app.retainedIds())
        app.selectTab(0)
        assertNotSame(initial, app.front)
        app.close()
    }

    @Test fun pushIsExplicitAndNeverNavigatesOrAcceptsSessionChanges() = runTest {
        val app = launchApp()
        var taps = 0
        app.requestNotifications = { taps++ }
        app.open("perk:notifications", app.front)
        assertEquals(1, taps)
        server.answer = { 200 to """{"token":"not-a-session","redirect":"/other"}""" }
        assertTrue(app.client.pushEvent("/device", "token", "test+abc"))
        assertTrue(app.client.pushEvent("/device", "denied", ""))
        assertFalse(app.client.pushEvent("//elsewhere", "token", "secret"))
        assertEquals("event=token&token=test%2Babc&platform=android", server.requests.first().body!!.decodeToString())
        assertNull(app.client.tokens.token)
        assertEquals("/", app.front.path)
        app.close()
    }

    @Test fun multipleLinkHostsGuardNavigationAndPersistSite() = runTest {
        val store = MemoryPreferences()
        val settings = AppConfig.of(Json.parse("""
            {"server":"https://app.example","link_hosts":["a.example","link.example"],
             "tabs":[{"label":"First","path":"/"},{"label":"Second","path":"/other"}]}
        """))
        server.answer = { 200 to """{"s":{"todos":[]}}""" }
        val app = launchApp(settings, store)
        app.selectTab(1)
        val previous = app.retainedIds()
        app.open("perk:host/evil.example", app.front)
        assertNull(app.client.linkHost)
        var proceed: (() -> Unit)? = null
        app.front.confirmLeave = { proceed = it }
        assertTrue(app.deliver("https://a.example/protected?i=2#word"))
        assertNull(app.client.linkHost)
        assertEquals(1, app.view.value.tab)
        assertNotNull(proceed).invoke()
        advanceUntilIdle()
        assertEquals(0, app.view.value.tab)
        assertTrue(previous.none { it in app.retainedIds() })
        assertEquals(listOf(Field("i","2"), Field("fragment","word")), app.front.query)
        assertEquals("a.example", server.requests.last().headers["Perk-Link-Host"])
        assertTrue(server.requests.last().url.startsWith("https://app.example/"))
        app.open("perk:host/link.example", app.front)
        assertEquals("/", app.front.path)
        assertEquals("link.example", launchApp(settings, store).client.linkHost)
        app.open("perk:visit/evil.example/protected", app.front)
        app.open("perk:visit/a.example//evil.example/protected", app.front)
        assertEquals("link.example", app.client.linkHost)
        proceed = null
        app.front.confirmLeave = { proceed = it }
        app.open("perk:visit/a.example/protected", app.front)
        assertEquals("link.example", app.client.linkHost)
        assertNotNull(proceed).invoke()
        advanceUntilIdle()
        assertEquals("/protected", app.front.path)
        assertEquals("a.example", server.requests.last().headers["Perk-Link-Host"])
        assertEquals("link.example", launchApp(settings, store).client.linkHost)
        val single = launchApp(config, store)
        single.deliver("https://link.example/protected")
        advanceUntilIdle()
        assertNull(server.requests.last().headers["Perk-Link-Host"])
        single.close()
        app.close()
    }
}
