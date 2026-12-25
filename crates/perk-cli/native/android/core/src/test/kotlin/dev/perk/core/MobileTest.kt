package dev.perk.core

import kotlin.test.*
import kotlinx.coroutines.test.runTest
import kotlin.io.path.createTempDirectory

class MobileTest {
    @Test fun offlineQueueAndAccess() = runTest {
        val home = createTempDirectory().toFile()
        try {
            val client = Client("https://app.test", "1", MemoryTokenStore("a"))
            val spec = Json.parse("""{"path":"/sync","name":"tasks","status":"sync"}""")
            fun open() = LocalCollection(spec, client, home, this)
            val screen = Screen(Json.parse("""{"v":1,"state":{"tasks":{},"sync":{}}}"""), emptyMap())
            fun state(c: LocalCollection, key: String): Json? {
                c.apply(screen)
                return screen.state["sync"]?.json()?.get(key)
            }
            val first = Json.parse("""{"status":"success","data":{"owner":"red","cursor":1,"lifetime":null,"events":[{"sequence":1}],"records":[{"id":"x","title":"milk","revision":1}]}}""")
            val c = open()
            c.accept(first, null)
            c.accept(first, null)
            assertEquals(1.0, state(c,"unread")?.number)
            val name = Json.Str("tasks")
            val local = Json.parse("""{"name":"notes","path":"","id":"journal","status":"sync"}""")
            val notes = Json.Str("notes")
            LocalCollection(local,client,home,this).edit("put",listOf(notes,Json.parse("""{"id":"x","title":"A"}""")))
            val restarted = LocalCollection(local,client,home,this)
            val query = restarted.edit("query",listOf(notes,Json.parse("""{"field":"title","equals":"A"}""")))
            assertEquals("A",query["data"]?.array?.first()?.get("title")?.string)
            assertNull(restarted.pending())
            c.edit("read", listOf(name))
            c.edit("put", listOf(name, Json.parse("""{"id":"x","done":true}""")))
            c.edit("put", listOf(name, Json.parse("""{"id":"y","title":"bread"}""")))
            c.edit("delete", listOf(name, Json.Str("y"), Json.Num(0.0)))
            val restored = open()
            assertEquals(3.0, state(restored,"pending")?.number)
            assertEquals(0.0, state(restored,"unread")?.number)
            assertEquals(c.pending(), restored.pending())
            val conflict = Json.parse("""{"status":"conflict","data":{"owner":"red","cursor":4,"gap":true,"lifetime":60,"events":[{"sequence":4}],"records":[{"id":"x","revision":4,"deleted":true}]}}""")
            restored.accept(conflict, restored.pending())
            assertEquals(true, state(restored,"gap")?.bool)
            assertEquals("y", restored.pending()?.get("id")?.string)
            assertEquals(1, state(restored,"conflicts")?.array?.size)
            assertFails { restored.accept(first, null) }
            restored.edit("resolve", listOf(name, requireNotNull(state(restored,"conflicts")?.array?.first()?.get("op")), Json.Str("new")))
            restored.apply(screen)
            assertEquals("milk", screen.state["tasks"]?.json()?.array?.first()?.get("title")?.string)
            client.tokens.token = "b"
            assertEquals(true, state(open(),"locked")?.bool)
            client.tokens.token = "a"
            restored.lock()
            assertEquals(true, state(open(),"locked")?.bool)
            val reverified = open()
            reverified.accept(conflict, null)
            assertEquals(3.0, state(reverified,"pending")?.number)
            val other = LocalCollection(spec,client,home.resolve("second"),this)
            other.accept(first,null)
            fun update(rev:Int,status:String="success") = Json.parse("""{"status":"$status","data":{"owner":"red","cursor":$rev,"lifetime":null,"events":[],"records":[{"id":"x","revision":$rev}]}}""")
            other.accept(update(2),null)
            other.edit("put",listOf(name,Json.parse("""{"id":"x","revision":1,"title":"A"}""")))
            val op = requireNotNull(other.pending())
            assertEquals(1.0,op["base"]?.number)
            other.accept(update(2,"conflict"),op)
            other.accept(update(3),null)
            other.edit("resolve",listOf(name,requireNotNull(op["op"]),Json.Str("retry")))
            assertEquals(2.0,other.pending()?.get("base")?.number)
            assertEquals(Json.parse("""{"title":"A"}"""),other.pending()?.get("patch"))
            val online = Json.parse("""{"data":{"owner":"red","cursor":4,"lifetime":0,"events":[],"records":[]}}""")
            reverified.accept(online, null)
            assertEquals(true, state(open(),"locked")?.bool)
        } finally { home.deleteRecursively() }
    }

    @Test fun queuedPhotosSurviveRestart() = runTest {
        val home=createTempDirectory().toFile()
        try {
            val client=Client("https://app.test","1",MemoryTokenStore("a"))
            val spec=Json.parse("""{"path":"/sync","name":"reports","status":"sync"}""")
            fun open()=LocalCollection(spec,client,home,this)
            val c=open()
            c.accept(Json.parse("""{"data":{"owner":"red","cursor":0,"lifetime":null,"events":[],"records":[]}}"""),null)
            val files=Json.Arr((1..3).map {Json.Str(requireNotNull(c.capture(byteArrayOf(it.toByte()))))})
            val name=Json.Str("reports")
            val id=Json.Str("r")
            c.edit("put",listOf(name,Json.Obj(mapOf("id" to id,"attachments" to files))))
            val saved=open()
            assertEquals(files,saved.pending()?.get("patch")?.get("attachments"))
            val last=requireNotNull(files.array?.last()?.string)
            assertContentEquals(byteArrayOf(3),saved.attachment(last))
            client.tokens.token="other"
            assertNull(saved.attachment(last))
            client.tokens.token="a"
            saved.edit("cancelTransfer",listOf(name,id))
            val paused=open()
            assertNull(paused.pending())
            paused.edit("retryTransfer",listOf(name,id))
            assertEquals(c.pending(),paused.pending())
        } finally {home.deleteRecursively()}
    }

    @Test fun typingAboveLargeList() {
        val screen = Screen(Json.parse("""{"v":1,"state":{"items":{},"draft":{"lit":""}},"tree":[{"widget":"List","attrs":{},"children":[{"each":{"path":["items"]},"item":"item","key":{"path":["item"]},"body":[{"widget":"Text","attrs":{},"children":[{"expr":{"path":["item"]}}]}]}]}]}"""), emptyMap())
        screen.set("items", Val.Arr((1..1000).map { Val.Str(it.toString()) }))
        val first = screen.resolve(emptyList())
        assertEquals(1000, (first.tree.first() as ResolvedNode.Widget).children.size)
        fun time(reuse: Boolean): Double {
            var prior = first
            val start = System.nanoTime()
            for (i in 1..10) {
                screen.set("draft", Val.Str(i.toString()))
                prior = screen.resolve(emptyList(), previous = if (reuse) prior else null, changed = setOf("draft"))
                assertEquals(if (reuse) 1 else 0, prior.reusedLists)
            }
            return (System.nanoTime() - start) / 1e6
        }
        println("1000 rows, 10 resolutions. Full " + time(false) + " ms, reused " + time(true) + " ms")
        screen.set("items", Val.Arr((2..1001).map { Val.Str(it.toString()) }))
        assertEquals(999, screen.resolve(emptyList(), previous = first, changed = setOf("items")).reusedRows)
        screen.set("items", Val.Arr(emptyList()))
        assertEquals(0, screen.resolve(emptyList(), previous = first, changed = setOf("items")).reusedLists)
    }

    @Test fun capturedInputAndListReuse() = runTest {
        val s = Screen(Json.parse("""{"v":1,"state":{"draft":{"lit":"a"}},"functions":{"save":{"steps":[{"let":"input","value":{"path":["draft"]}},{"effect":"copy","args":[{"path":["input"]}]},{"if":{"left":{"path":["input"]},"op":"===","right":{"path":["draft"]}},"then":[{"set":"draft","op":"=","expr":{"lit":""}}]}]}},"tree":[{"widget":"List","children":[{"widget":"Text","children":[{"text":"row"}]}]}]}"""), emptyMap())
        val view = s.resolve(emptyList())
        val bound = Bound(Json.parse("""{"run":"save"}"""), emptyList())
        val program = requireNotNull(ActionProgram.bind(bound, s, null))
        program.run({ s }, { key, value -> s.set(key, value) }) { _, args ->
            assertEquals("a",args.first().string)
            s.set("draft", Val.Str("new"))
            outcome("success")
        }
        assertEquals("new", s.state["draft"]?.json()?.string)
        assertEquals(1, s.resolve(emptyList(), previous = view, changed = setOf("draft")).reusedLists)
    }
}
