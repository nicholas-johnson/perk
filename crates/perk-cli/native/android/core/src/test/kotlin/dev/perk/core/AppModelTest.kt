package dev.perk.core

import java.io.File
import java.io.IOException
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertSame
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.advanceTimeBy

/** Answers requests from memory, and remembers what was asked. */
class FakeServer : Transport {
    val requests = ArrayList<HttpRequest>()
    var answer: (HttpRequest) -> Pair<Int, String> = { 404 to """{"error":"Not found."}""" }

    /** `GET /todos/__data.json?__client=native`, without the server's name. */
    val lines: List<String> get() = requests.map { "${it.method} ${it.url.removePrefix("https://app.test")}" }

    override fun send(request: HttpRequest): HttpResponse {
        requests.add(request)
        val (status, body) = answer(request)
        if (status == 0) throw IOException("offline")
        return HttpResponse(status, body.toByteArray(Charsets.UTF_8))
    }
}

@OptIn(ExperimentalCoroutinesApi::class)
class AppModelTest {
    @Test fun serviceIdentityAndLifecycle() = runTest {
        val model = app(FakeServer())
        val registry = ServiceRegistry()
        val events = mutableListOf<String>()
        model.makeService = { _, _, _ -> object : ServiceBinding {
            override fun refresh(request: ResolvedNode.Widget, active: Boolean, emit: (String, String) -> Unit) {
                events += if (active) request.attr("value-text")!! else "paused"
            }
            override fun close() { events += "closed" }
            override suspend fun dispatch(command: Json) = command
        } }
        fun resolve(key: String, value: String, active: Boolean = true) {
            val doc = Json.parse("""{"v":1,"tree":[{"widget":"Service","attrs":{"name":{"lit":"Probe"},
              "identity":{"lit":"$key"},"value-text":{"lit":"$value"}}}]}""")
            val resolved = Screen(doc, emptyMap()).resolve(emptyList())
            assertTrue(resolved.tree.isEmpty())
            registry.update(resolved.services, model.stack.first(), model, active, this)
        }
        resolve("one", "A")
        resolve("one", "A")
        resolve("one", "B")
        resolve("one", "B", false)
        resolve("two", "C")
        registry.close()
        assertEquals(listOf("A", "B", "paused", "closed", "C", "closed"), events)
        model.close()
    }

    @Test
    fun recordListValidatesEveryFieldBeforeMount() {
        val schema = Json.parse("""[{"id":"string","enabled":"boolean"}]""")
        assertNull(schema.invalidPath(Json.parse("""[{"id":"a","enabled":true}]"""), "items"))
        val wrong = Json.parse("""[{"id":"a","enabled":true},{"id":"b","enabled":"false"}]""")
        assertEquals("items[1].enabled", schema.invalidPath(wrong, "items"))
        assertEquals("items[0].enabled", schema.invalidPath(Json.parse("""[{"id":"a"}]"""), "items"))
        assertEquals("items[0]", schema.invalidPath(Json.parse("""[{"id":"a","enabled":true,"extra":1}]"""), "items"))
    }

    @Test
    fun streamLargeFileWithAndWithoutProviderLength() = kotlinx.coroutines.runBlocking {
        val limit = 50 * 1024 * 1024
        val server = com.sun.net.httpserver.HttpServer.create(java.net.InetSocketAddress("127.0.0.1", 0), 0)
        val received = java.util.concurrent.atomic.AtomicLong()
        server.createContext("/upload") { exchange ->
            exchange.use {
                received.set(it.requestBody.use { body -> body.transferTo(java.io.OutputStream.nullOutputStream()) })
                val reply = """{"uploaded":true}""".toByteArray()
                it.sendResponseHeaders(200, reply.size.toLong())
                it.responseBody.use { out -> out.write(reply) }
            }
        }
        server.start()
        try {
            val client = Client("http://127.0.0.1:" + server.address.port, "1", MemoryTokenStore())
            val attrs = mapOf("action" to Json.Str("/upload"), "maxBytes" to Json.Str(limit.toString()), "name" to Json.Str("document"))
            val widget = ResolvedNode.Widget("FilePicker", "file", attrs, emptyMap(), emptyList(), null, emptyList())
            val closed = java.util.concurrent.atomic.AtomicBoolean()
            fun file(n: Int, size: Long?) = StreamingFile("document", "text/plain", size) {
                object : java.io.InputStream() {
                    var remaining = n
                    override fun close() { closed.set(true) }
                    override fun read(): Int = error("Expected bulk reads")
                    override fun read(bytes: ByteArray, off: Int, len: Int): Int {
                        require(len <= 65536)
                        if (remaining == 0) return -1
                        return minOf(len, remaining).also { remaining -= it }
                    }
                }
            }
            val fractions = mutableListOf<Double>()
            assertEquals("uploaded", client.streamUpload(widget, file(limit, limit.toLong())) { fractions.add(it) })
            assertTrue(received.get() in (limit + 1L)..(limit + 1024L))
            assertTrue(fractions.first() < 1.0 && fractions.last() == 1.0)
            assertEquals("tooLarge", client.streamUpload(widget, file(limit + 1, null)) {})
            assertTrue(closed.getAndSet(false))
            val cancelled = launch {
                val job = coroutineContext[kotlinx.coroutines.Job]!!
                client.streamUpload(widget, file(limit, limit.toLong())) {
                    if (it > 0.01) job.cancel()
                }
                error("Cancelled transfer returned a result")
            }
            cancelled.join()
            assertTrue(cancelled.isCancelled)
            assertTrue(closed.get(), "Cancelling an upload should close the provider")
        } finally {
            server.stop(0)
        }
    }

    /** The screens the vectors were compiled from, as an app. */
    private fun manifest(): Manifest {
        val cases = Json.parse(File(System.getProperty("perk.vectors"), "screens.json").readText(Charsets.UTF_8))["cases"]!!.array!!
        fun document(name: String) = cases.first { it["name"]?.string == name }["document"]!!
        fun screen(path: String, name: String, params: List<String> = emptyList()) = Json.Obj(
            mapOf("path" to Json.Str(path), "params" to Json.Arr(params.map { Json.Str(it) }), "optional" to Json.Arr(emptyList()), "document" to document(name)),
        )
        return Manifest(
            Json.Obj(
                mapOf(
                    "v" to Json.Num(1.0),
                    "screens" to Json.Arr(
                        listOf(screen("/", "counter"), screen("/requests", "requests"), screen("/editors", "editors"), screen("/dependent", "dependent poll"), screen("/todos", "todos"), screen("/search", "search"), screen("/blog/{slug}", "blog post", listOf("slug")), screen("/login", "counter")),
                    ),
                    "not_found" to Json.Null,
                ),
            ),
        )
    }

    private fun TestScope.app(server: FakeServer, tokens: MemoryTokenStore = MemoryTokenStore()): AppModel {
        val dispatcher = StandardTestDispatcher(testScheduler)
        return AppModel(AppConfig("https://app.test/", "1.2.0"), manifest(), tokens, server, dispatcher, dispatcher)
    }

    private val AppModel.stack get() = view.value.stack
    private val ScreenSession.phase get() = view.value.phase
    private val ScreenSession.tree get() = view.value.resolved.tree

    private fun widgets(nodes: List<ResolvedNode>, name: String): List<ResolvedNode.Widget> = nodes.flatMap { node ->
        if (node is ResolvedNode.Widget) (if (node.widget == name) listOf(node) else emptyList()) + widgets(node.children, name) else emptyList()
    }

    private fun texts(nodes: List<ResolvedNode>): List<String> = nodes.flatMap { node ->
        when (node) {
            is ResolvedNode.Text -> listOf(node.text)
            is ResolvedNode.Widget -> texts(node.children)
            is ResolvedNode.Loading -> listOf("loading ${node.source}")
            is ResolvedNode.Failed -> listOf("failed: ${node.message}")
        }
    }

    @Test fun independentEditorsAndLateCommand() = runTest {
        val server = FakeServer()
        val app = app(server)
        server.answer = { request ->
            if (request.method == "POST") 200 to """{"status":"success"}"""
            else 200 to """{"s":{"original":{"paragraph":{"original_text":"Hello"}}}}"""
        }
        app.open("/editors", app.stack.last())
        runCurrent()
        val page = app.stack.last()
        fun buttons(attribute: String) = widgets(page.tree, "Button").filter { it.attr(attribute) != null }
        fun click(label: String) = page.send(widgets(page.tree, "Button").single { label in texts(it.children) }.id, "click")
        assertEquals(2, server.requests.count { "__only=original" in it.url })
        assertEquals(4, texts(page.tree).count { it.endsWith("fresh") })
        page.send(widgets(page.tree, "TextField").last().id, "input", "Edited")
        page.submit(buttons("command").last())
        runCurrent()
        assertEquals(1, texts(page.tree).count { it == "success" })
        val payload = Json.parse(server.requests.last().body!!.decodeToString())
        assertEquals("Edited", payload["draft"]?.string)
        assertEquals("B", payload["id"]?.string)
        page.refresh(buttons("refresh").last().attr("refresh")!!)
        assertEquals(1, texts(page.tree).count { "stale" in it })
        runCurrent()
        assertEquals(2, server.requests.count { "id=B" in it.url })
        assertEquals(listOf("", "", "", "Edited"), widgets(page.tree, "TextField").map { it.attr("value") })
        page.submit(buttons("command").last())
        click("Remove B")
        click("Reset order")
        runCurrent()
        assertEquals(4, texts(page.tree).count { it == "idle" })
        assertEquals("", widgets(page.tree, "TextField").last().attr("value"))
        app.close()
    }

    @Test fun rescheduleDependentPoll() = runTest {
        val server = FakeServer()
        val app = app(server)
        var id = "1"
        var result = """{"title":"Title","live":true}"""
        server.answer = { request ->
            if ("__only=chapter" in request.url) 200 to """{"s":{"chapter":$result}}"""
            else 200 to """{"s":{"book":{"id":"$id"}}}"""
        }
        app.open("/dependent", app.stack.last())
        runCurrent()
        val page = app.stack.last()
        fun toggle() = page.send(widgets(page.tree, "Button").single().id, "click")
        fun reads() = server.requests.count { "__only=chapter" in it.url }
        assertEquals(1, reads())
        result = """{"title":"Quiet"}"""
        advanceTimeBy(3001)
        assertEquals(2, reads())
        result = """{"title":"Over","closed":true}"""
        advanceTimeBy(8000)
        assertEquals(3, reads())
        advanceTimeBy(29998)
        assertEquals(3, reads())
        advanceTimeBy(2)
        assertEquals(4, reads())
        toggle()
        advanceTimeBy(60000)
        assertEquals(4, reads())
        toggle()
        runCurrent()
        assertEquals(5, reads())
        page.refresh("book")
        runCurrent()
        assertEquals(5, reads())
        id = "2"
        page.refresh("book")
        runCurrent()
        assertEquals(6, reads())
        assertTrue("id=2" in server.requests.last().url)
        app.close()
    }

    @Test fun privateFormRefreshAndPolling() = runTest {
        val server = FakeServer()
        val tokens = MemoryTokenStore("same")
        val app = app(server, tokens)
        var id = "1"
        server.answer = { request ->
            if (request.method == "POST") 200 to """{"status":"success","data":{"id":1}}"""
            else 200 to """{"s":{"balance":{"id":"$id","name":"Name $id","total":9},"catalogue":{"title":"Books"}}}"""
        }
        app.selectProfile("A", app.stack.last())
        app.open("/requests", app.stack.last())
        runCurrent()
        val page = app.stack.last()
        fun field() = widgets(page.tree, "TextField").single()
        assertEquals("fresh", page.view.value.title)
        assertEquals("Name 1", field().attr("value"))
        assertEquals("A", server.requests.last().headers["Perk-Expected-Profile"])
        page.send(field().id, "input", "Draft")
        page.refresh("balance")
        assertEquals("loading", page.view.value.title)
        assertTrue(widgets(page.tree, "TextField").isEmpty())
        runCurrent()
        assertEquals("Draft", field().attr("value"))
        page.submit(widgets(page.tree, "Button").single())
        runCurrent()
        val payload = Json.parse(server.requests.single { it.method == "POST" }.body!!.decodeToString())
        assertEquals("Draft", payload["draft"]?.string)
        assertEquals(1.0, payload["amount"]?.number)
        assertTrue("success" in texts(page.tree))
        val count = server.requests.size
        advanceTimeBy(10001)
        assertEquals(count + 1, server.requests.size)
        app.suspendPolling()
        advanceTimeBy(30000)
        assertEquals(count + 1, server.requests.size)
        assertEquals(1, server.requests.count { "__only=catalogue" in it.url })
        id = "2"
        app.resume()
        runCurrent()
        assertEquals("Name 2", field().attr("value"))
        server.answer = { 503 to "{}" }
        page.refresh("balance")
        runCurrent()
        assertEquals("failed", page.view.value.title)
        assertTrue(widgets(page.tree, "TextField").isEmpty())
        app.selectProfile("B", page)
        runCurrent()
        assertTrue(page.tree.isEmpty())
        assertEquals("same", tokens.token)
        assertEquals("B", app.client.profile)
        app.close()
    }

    @Test fun staleRepliesAndUnknownWrites() = runTest {
        val server = FakeServer()
        val tokens = MemoryTokenStore("same")
        val app = app(server, tokens)
        runCurrent()
        val client = app.client
        client.profile = "A"
        for (status in listOf(200, 401)) {
            server.answer = {
                client.profile = "B"
                client.profile = "A"
                status to """{"token":"other","redirect":"/login"}"""
            }
            assertTrue(client.post("/save", emptyList()) is Answer.Failed)
            assertEquals("same", tokens.token)
        }
        val count = server.requests.size
        for ((code, expected) in listOf(0 to "unknown", 202 to "pending", 409 to "conflict", 422 to "invalid")) {
            server.answer = { code to """{"errors":{"name":"Required"}}""" }
            val result = app.stack.last().command("/save", Json.Obj(emptyMap()))
            assertEquals(expected, result?.get("status")?.string)
            if (code == 422) assertEquals("Required", result?.get("errors")?.get("name")?.string)
        }
        assertEquals(count + 4, server.requests.size)
        app.close()
    }

    private val tasks =
        """{"s":{"list":{"show":"all","showAll":true,"showOpen":false,"showDone":false,"emptyLabel":"Nothing to do.","leftLabel":"1 task left","hasDone":false,"items":[{"id":"t1","text":"Buy milk","done":false,"textClass":"open","toggleLabel":"Finish Buy milk","note":null}]}}}"""

    @Test
    fun profileActionKeepsNativeResultsAndNeverReplaysALostPost() = runTest {
        val server = FakeServer()
        val client = Client("https://app.test", "1", MemoryTokenStore("alice"), server, StandardTestDispatcher(testScheduler))
        val path = "/account/profile"
        server.answer = { 400 to """{"errors":{"name":"Required"},"values":{"name":""}}""" }
        assertEquals(Answer.Failed(Failure.Message("Required")), client.post(path, listOf(Field("name", ""))))
        server.answer = { 200 to """{"redirect":"/account","token":"alice"}""" }
        assertEquals(Answer.Ok(PostResult("/account")), client.post(path, listOf(Field("name", "Alice L"))))
        assertEquals("native", server.requests[1].headers["Perk-Client"])
        assertEquals("Bearer alice", server.requests[1].headers["Authorization"])
        server.answer = { 0 to "" }
        assertTrue(client.post(path, listOf(Field("name", "Another"))) is Answer.Failed)
        assertEquals(List(3) { "POST /account/profile" }, server.lines)
    }

    @Test
    fun olderBundledScreenIgnoresNewServerFields() = runTest {
        val server = FakeServer()
        val body = tasks.replace("{\"show\":", """{"control":{"widget":"NativeView","name":"Dial"},"show":""")
        server.answer = { 200 to body }
        val app = app(server)
        advanceUntilIdle()
        app.open("/todos", app.stack[0])
        advanceUntilIdle()
        val screen = app.stack[1]
        assertEquals("1.2.0", server.requests.first().headers["Perk-App-Version"])
        assertEquals(ScreenSession.Phase.Ready, screen.phase)
        assertTrue("0. Buy milk" in texts(screen.tree))
        assertTrue(widgets(screen.tree, "NativeView").isEmpty())
    }

    @Test
    fun aScreenWithNoSourcesAsksTheServerForNothing() = runTest {
        val server = FakeServer()
        val app = app(server)
        advanceUntilIdle()
        assertEquals(1, app.stack.size)
        assertEquals(ScreenSession.Phase.Ready, app.stack[0].phase)
        assertEquals("Hello", app.stack[0].view.value.title)
        assertEquals(emptyList(), server.lines)
    }

    @Test
    fun aConfigRefusesPlainHttpOutsideADebugBuild() {
        assertFailsWith<ConfigError> { AppConfig("http://example.com", "1") }
        assertFailsWith<ConfigError> { AppConfig("http://localhost:3000", "1") }
        assertFailsWith<ConfigError> { AppConfig("http://example.com", "1", dev = true) }
        assertFailsWith<ConfigError> { AppConfig("example.com", "1") }
        assertEquals("http://localhost:3000", AppConfig("http://localhost:3000/", "1", dev = true).server)
        assertEquals("http://10.0.2.2:3000", AppConfig("http://10.0.2.2:3000", "1", dev = true).server)
        assertEquals("https://example.com", AppConfig("https://example.com", "1").server)
    }

    @Test
    fun serverDataLoadsBeforeTheScreenShowsAndAnActionStartsItAgain() = runTest {
        val server = FakeServer()
        server.answer = { if (it.method == "POST") 200 to """{"redirect":"/todos","token":"tok-1"}""" else 200 to tasks }
        val tokens = MemoryTokenStore()
        val app = app(server, tokens)
        advanceUntilIdle()
        app.open("/todos", app.stack[0])
        val todos = app.stack[1]
        assertEquals(ScreenSession.Phase.Loading, todos.phase)
        advanceUntilIdle()
        assertEquals(ScreenSession.Phase.Ready, todos.phase)
        assertEquals(listOf("GET /todos/__data.json?__client=native"), server.lines)
        assertTrue("0. Buy milk" in texts(todos.tree))

        // Typing fills `draft`, and the Add button posts it.
        todos.send(widgets(todos.tree, "TextField")[0].id, "input", "Walk the dog")
        val add = widgets(todos.tree, "Button")[0]
        assertEquals("/add", add.attr("action"))
        assertFalse(add.has("disabled"))
        app.post("/add", add.fields ?: emptyList(), todos, reset = "draft")
        advanceUntilIdle()

        val post = server.requests[1]
        assertEquals("POST", post.method)
        assertEquals("https://app.test/add", post.url)
        assertEquals("native", post.headers["Perk-Client"])
        assertEquals("1.2.0", post.headers["Perk-App-Version"])
        assertNull(post.headers["Authorization"])
        assertEquals("text=Walk+the+dog&show=all", String(post.body!!, Charsets.UTF_8))

        // The token is kept and sent from then on. The same screen stays in
        // front, back at its initial state, with data loaded again.
        assertEquals("tok-1", tokens.token)
        assertEquals(2, app.stack.size)
        assertSame(todos, app.stack[1])
        assertEquals("GET /todos/__data.json?__client=native", server.lines.last())
        assertEquals("Bearer tok-1", server.requests.last().headers["Authorization"])
        assertEquals("", widgets(todos.tree, "TextField")[0].attr("value"))
        assertTrue(widgets(todos.tree, "Button")[0].has("disabled"))
    }

    @Test
    fun sameScreenRedirectReloadsAfterLogoutOrSessionReplacement() = runTest {
        for (replacement in listOf(null, "fresh")) {
            val server = FakeServer()
            val token = replacement?.let { "\"$it\"" } ?: "null"
            server.answer = { if (it.method == "POST") 200 to """{"redirect":"/todos","token":$token}""" else 200 to tasks }
            val tokens = MemoryTokenStore("stale")
            val app = app(server, tokens)
            advanceUntilIdle()
            app.open("/todos", app.stack[0])
            advanceUntilIdle()
            val privateScreen = app.stack.last()
            app.post(if (replacement == null) "/logout" else "/add", emptyList(), privateScreen)
            advanceUntilIdle()
            assertEquals(replacement, tokens.token)
            assertEquals(ScreenSession.Phase.Ready, app.stack.last().phase)
            assertEquals("GET /todos/__data.json?__client=native", server.lines.last())
            assertEquals(replacement?.let { "Bearer $it" }, server.requests.last().headers["Authorization"])
            assertTrue(privateScreen.tree.isEmpty())
        }
    }

    @Test
    fun a401OpensTheLoginScreenInPlaceOfTheOneThatNeededAUser() = runTest {
        val server = FakeServer()
        server.answer = { 401 to """{"error":"Please sign in."}""" }
        val tokens = MemoryTokenStore("stale")
        val app = app(server, tokens)
        advanceUntilIdle()
        app.open("/todos", app.stack[0])
        advanceUntilIdle()
        assertEquals(listOf("/", "/login"), app.stack.map { it.path })
        assertNull(tokens.token, "a token the server refused is forgotten")

        // Signing in goes where the action says, and login is not left behind.
        server.answer = { if (it.method == "POST") 200 to """{"redirect":"/todos","token":"fresh"}""" else 200 to tasks }
        app.post("/login", listOf(Arg("email", "a@b.c"), Arg("skip", null)), app.stack[1])
        advanceUntilIdle()
        assertEquals(listOf("/", "/todos"), app.stack.map { it.path })
        assertEquals("fresh", tokens.token)
        assertEquals(ScreenSession.Phase.Ready, app.stack[1].phase)
        assertEquals("email=a%40b.c", String(server.requests.first { it.method == "POST" }.body!!, Charsets.UTF_8))

        // Signing out answers with no token, and the stored one is cleared.
        server.answer = { if (it.method == "POST") 200 to """{"redirect":"/login","token":null}""" else 200 to tasks }
        app.post("/logout", emptyList(), app.stack[1])
        advanceUntilIdle()
        assertEquals(listOf("/", "/login"), app.stack.map { it.path })
        assertNull(tokens.token)
    }

    @Test
    fun anOldBuildIsToldToUpdate() = runTest {
        val server = FakeServer()
        server.answer = { 426 to """{"error":"Update Todos to keep using it.","min_version":"2.0.0"}""" }
        val app = app(server)
        app.open("/todos", app.stack[0])
        advanceUntilIdle()
        assertEquals("Update Todos to keep using it.", app.view.value.updateRequired)
    }

    @Test
    fun aFailedLoadOffersRetryAndAFailedActionSaysWhy() = runTest {
        val server = FakeServer()
        server.answer = { 0 to "" }
        val app = app(server)
        app.open("/todos", app.stack[0])
        val todos = app.stack[1]
        advanceUntilIdle()
        val phase = todos.phase
        assertTrue(phase is ScreenSession.Phase.Failed && phase.message.contains("could not be reached"), "$phase")

        server.answer = { if (it.method == "POST") 400 to """{"errors":{"text":"Write something first."},"values":{}}""" else 200 to tasks }
        todos.retry()
        advanceUntilIdle()
        assertEquals(ScreenSession.Phase.Ready, todos.phase)
        app.post("/add", listOf(Arg("text", "")), todos)
        assertEquals("Write something first.", app.view.value.alert)
        assertEquals(2, app.stack.size)
    }

    @Test
    fun aClientSourceLoadsWhenItIsReachedAndAgainWhenItsArgumentsChange() = runTest {
        val server = FakeServer()
        server.answer = {
            if (it.url.contains("q=rust")) 200 to """{"s":{"results":{"total":1,"hits":[{"slug":"rust","title":"Rust"}]}}}""" else 200 to """{"s":{"results":{"total":0,"hits":[]}}}"""
        }
        val app = app(server)
        app.open("/search", app.stack[0])
        val search = app.stack[1]
        advanceUntilIdle()
        assertEquals(ScreenSession.Phase.Ready, search.phase)
        assertEquals(emptyList(), server.lines, "nothing loads until the source is on screen")

        search.send(widgets(search.tree, "Button")[0].id, "click")
        assertTrue("loading results" in texts(search.tree))
        advanceUntilIdle()
        assertEquals(listOf("GET /search/__data.json?q=&kind=post&__client=native&__only=results"), server.lines)
        assertTrue("0 of 0" in texts(search.tree))

        val field = widgets(search.tree, "TextField")[0]
        search.send(field.id, "input", "rust")
        assertTrue("loading results" in texts(search.tree))
        advanceUntilIdle()
        assertEquals("GET /search/__data.json?q=rust&kind=post&__client=native&__only=results", server.lines.last())
        assertTrue("1 of 1" in texts(search.tree))

        // Going back to arguments already loaded asks for nothing.
        val count = server.requests.size
        search.send(field.id, "input", "")
        assertTrue("0 of 0" in texts(search.tree))
        advanceUntilIdle()
        assertEquals(count, server.requests.size)

        // A row's link opens the screen for that path, with its parameter.
        search.send(field.id, "input", "rust")
        val row = widgets(search.tree, "Row")[0]
        server.answer = { 200 to """{"s":{"post":{"title":"Rust","next":"go"}}}""" }
        app.open(row.attr("href") ?: "", search)
        advanceUntilIdle()
        assertEquals(listOf("/", "/search", "/blog/rust"), app.stack.map { it.path })
        assertEquals("rust", app.stack[2].view.value.title)
        assertEquals("GET /blog/rust/__data.json?__client=native", server.lines.last())

        // Going back loads the screen in front again and keeps its state.
        app.pop(2)
        assertEquals(2, app.stack.size)
        assertEquals("rust", widgets(search.tree, "TextField")[0].attr("value"))
    }

    @Test
    fun linksLeaveTheAppWhenThereIsNoScreenForThem() = runTest {
        val app = app(FakeServer())
        val opened = ArrayList<String>()
        app.openUrl = { opened.add(it) }
        app.open("/pricing?plan=pro", app.stack[0])
        app.open("https://example.com/x", app.stack[0])
        app.open("mailto:a@b.c", app.stack[0])
        app.open("#top", app.stack[0])
        assertEquals(listOf("https://app.test/pricing?plan=pro", "https://example.com/x", "mailto:a@b.c"), opened)
        assertEquals(1, app.stack.size)
    }

    @Test
    fun aPathTheServerDoesNotHaveIsNotFound() = runTest {
        val app = app(FakeServer())
        app.open("/blog/missing", app.stack[0])
        advanceUntilIdle()
        assertEquals(ScreenSession.Phase.NotFound, app.stack[1].phase)
    }
}

@OptIn(ExperimentalCoroutinesApi::class)
class InstallationTest {
    private fun config(server: String = "https://api.test", flag: String = "true") =
        AppConfig.of(Json.parse("""{"server":"$server","installation_id":$flag}"""))

    @Test
    fun installationIsOptInRandomPersistentAndServerScoped() {
        val dir = kotlin.io.path.createTempDirectory("perk-install").toFile()
        val other = kotlin.io.path.createTempDirectory("perk-install").toFile()
        try {
            val original = AppConfig.of(Json.parse("""{"server":"https://api.test"}"""))
            assertNull(original.installation(dir))
            assertNull(config(flag = "false").installation(dir))
            assertNull(config(flag = "\"true\"").installation(dir))
            assertTrue(dir.listFiles()!!.isEmpty())
            val id = requireNotNull(config().installation(dir))
            assertEquals(4, id.version())
            assertEquals(2, id.variant())
            assertEquals(id, config("https://api.test/").installation(dir))
            assertTrue(id != config().installation(other))
            assertTrue(id != config("https://second.test").installation(dir))
            assertNull(original.installation(dir))
            assertEquals(id, config().installation(dir))
            other.listFiles()!!.single().writeText("00000000-0000-0000-0000-000000000000")
            assertEquals(4, config().installation(other)?.version())
        } finally {
            dir.deleteRecursively()
            other.deleteRecursively()
        }
    }

    @Test
    fun installationOnlyTravelsInNativeRequestsToTheServer() = runTest {
        val dir = kotlin.io.path.createTempDirectory("perk-install").toFile()
        try {
            val server = FakeServer()
            server.answer = { 200 to """{"type":"success"}""" }
            val dispatcher = StandardTestDispatcher(testScheduler)
            val manifest = Manifest(Json.parse("""{"v":1,"screens":[]}"""))
            val tokens = MemoryTokenStore()
            val disabled = AppModel(config(flag = "false"), manifest, tokens, server, dispatcher, dispatcher, installationDirectory = dir)
            disabled.client.post("/test", emptyList())
            assertNull(server.requests.single().headers["Perk-Installation"])
            disabled.close()
            server.requests.clear()
            val app = AppModel(config(), manifest, tokens, server, dispatcher, dispatcher, installationDirectory = dir)
            val id = requireNotNull(config().installation(dir)).toString()
            app.client.post("/login", emptyList())
            tokens.token = "session"
            app.client.data("/", emptyList())
            app.client.upload("/upload", emptyList(), "file", SelectedFile("file", "image/png", byteArrayOf(1)))
            app.client.savePreference("/save", "k", "v", "id", "scope")
            app.client.pushEvent("/push", "denied", "")
            tokens.token = null
            app.client.post("/test", emptyList())
            val external = "https://other.test/foreign"
            var opened = ""
            app.openUrl = { opened = it }
            app.open(external, app.view.value.stack.last())
            assertEquals(external, opened)
            for (path in listOf(external, "//other.test", "@other.test", ".other.test", "/\\other.test")) {
                assertTrue(app.client.post(path, emptyList()) is Answer.Failed)
                assertTrue(app.client.data(path, emptyList()) is Answer.Failed)
            }
            assertEquals(6, server.requests.size)
            for (request in server.requests) {
                assertEquals(id, request.headers["Perk-Installation"])
                assertTrue(request.url.startsWith("https://api.test/"))
                assertFalse(id in request.url || id in request.body?.decodeToString().orEmpty())
            }
            app.close()
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun redirectCannotForwardTheInstallationHeader() = runTest {
        val calls = java.util.concurrent.CopyOnWriteArrayList<Pair<String, String?>>()
        val server = com.sun.net.httpserver.HttpServer.create(java.net.InetSocketAddress("127.0.0.1", 0), 0)
        server.createContext("/") { request ->
            calls.add(request.requestURI.path to request.requestHeaders.getFirst("Perk-Installation"))
            if (request.requestURI.path == "/redirected") {
                request.sendResponseHeaders(200, -1)
            } else {
                request.responseHeaders.add("Location", "http://localhost:${server.address.port}/redirected")
                request.sendResponseHeaders(307, -1)
            }
            request.close()
        }
        server.start()
        try {
            val id = java.util.UUID.randomUUID()
            val client = Client("http://127.0.0.1:${server.address.port}", "1", MemoryTokenStore(), installation = id)
            assertTrue(client.data("/", emptyList()) is Answer.Failed)
            assertTrue(client.post("/save", emptyList()) is Answer.Failed)
            assertEquals(listOf("/__data.json", "/save"), calls.map { it.first })
            assertTrue(calls.all { it.second == id.toString() })
        } finally {
            server.stop(0)
        }
    }
}
