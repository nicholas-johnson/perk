package dev.perk.core

import kotlin.io.path.createTempDirectory
import kotlin.system.measureNanoTime
import kotlin.test.*
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest

class KeyedListTest {
    private fun model() = Screen(Json.parse("""
{
    "v": 2, "state": {"items": {}, "sync": {}, "picked": {}, "label": {"lit":"A"}},
    "tree": [{"widget":"List","children":[
        {"each":{"path":["items"]},"item":"item","index":"i","key":{"path":["item","id"]},
         "body":[{"widget":"Button","attrs":{"label":{"path":["item","title"]},"index":{"path":["i"]}},
                  "on":{"click":{"set":"picked","op":"=","expr":{"path":["item","title"]}}},
                  "children":[{"expr":{"path":["label"]}}]}]}
    ]}]
}
    """), emptyMap())

    private fun slots(result: Resolved) = (result.lists.getValue("0").first.children as IndexedRows).slots

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test fun pointEditCost() = runTest {
        for (count in listOf(10, 1_000, 10_000)) {
            val screen = model()
            val key = "last[%]"
            fun row(id: String, title: String) = Val.Obj(mapOf("id" to Val.Str(id), "title" to Val.Str(title)))
            val original = List(count) { row(if (it == count - 1) key else it.toString(), "old") }
            val edited = original.toMutableList().apply { set(lastIndex, row(key, "new")) }
            var version = ListVersion()
            screen.set("items", Val.Arr(original), version)
            var result = screen.resolve(emptyList())
            val rows = slots(result)
            assertEquals(count, result.visitedRows)
            assertEquals(count, result.renderedRows)
            val untouched = rows.first()
            val last = rows.last()
            var untouchedEvents = 0
            var changedEvents = 0
            val dispatcher = UnconfinedTestDispatcher(testScheduler)
            val listener = backgroundScope.launch(dispatcher) { untouched.node.collect { untouchedEvents++ } }
            val updates = backgroundScope.launch(dispatcher) { last.node.collect { changedEvents++ } }
            var visits = 0
            var renders = 0
            // The two delivered snapshots differ only in the final row.
            val nanos = measureNanoTime {
                repeat(100) { edit ->
                    version = version.editing(key)
                    screen.set("items", Val.Arr(if (edit % 2 == 0) edited else original), version)
                    result = screen.resolve(emptyList(), previous = result)
                    visits += result.visitedRows
                    renders += result.renderedRows
                    assertEquals(if (edit % 2 == 0) "new" else "old", last.node.value?.attr("label"))
                }
            }
            println("$count keyed rows, 100 edits, $visits visits, $renders renders, ${nanos / 1e6} ms")
            assertEquals(100, visits)
            assertEquals(100, renders)
            assertSame(untouched, slots(result).first())
            assertSame(last, slots(result).last())
            listener.cancel()
            updates.cancel()
            assertEquals(1, untouchedEvents)
            assertEquals(101, changedEvents)
        }
    }

    @Test fun incomingDeltaAndDeletion() = runTest {
        val home = createTempDirectory().toFile()
        try {
            val client = Client("https://app.test", "1", MemoryTokenStore("a"))
            val spec = Json.parse("""{"path":"/sync","name":"items","status":"sync","query":null}""")
            val store = LocalCollection(spec, client, home, this)
            val screen = model()
            suspend fun receive(data: String, prior: Resolved? = null): Resolved {
                store.accept(Json.Obj(mapOf("data" to Json.parse(data))), null)
                store.apply(screen, spec)
                return screen.resolve(emptyList(), previous = prior)
            }
            val initial = receive("""{"owner":"red","cursor":1,"lifetime":null,"events":[],"records":[{"id":"a","title":"A"},{"id":"b","title":"B"}]}""")
            val edited = receive("""{"owner":"red","cursor":2,"lifetime":null,"delta":true,"events":[{"sequence":2,"record":{"id":"b","title":"new"}}]}""", initial)
            assertEquals(1, edited.visitedRows)
            assertEquals(1, edited.renderedRows)
            val id = requireNotNull(slots(edited)[1].id)
            assertTrue(screen.dispatch(edited, id, "click"))
            assertEquals("new", screen.state["picked"]?.text)
            val removed = receive("""{"owner":"red","cursor":3,"lifetime":null,"delta":true,"events":[{"sequence":3,"record":{"id":"b","deleted":true}}]}""", edited)
            assertEquals(1, slots(removed).size)
            assertFalse(screen.dispatch(removed, id, "click"))
        } finally {
            home.deleteRecursively()
        }
    }

    @Test fun collectionEditsAndFallback() = runTest {
        val home = createTempDirectory().toFile()
        try {
            val client = Client("https://app.test", "1", MemoryTokenStore("a"))
            val spec = Json.parse("""{"path":"","query":null,"name":"items","status":"sync"}""")
            val store = LocalCollection(spec, client, home, this)
            val screen = model()
            suspend fun put(id: String, title: String, revision: Int = 0) {
                val result = store.edit("put", listOf(Json.Str("items"), Json.Obj(mapOf(
                    "id" to Json.Str(id), "title" to Json.Str(title), "revision" to Json.Num(revision.toDouble())
                ))))
                assertEquals("success", result["status"]?.string)
            }
            put("a", "first")
            put("b", "second")
            store.apply(screen, spec)
            var result = screen.resolve(emptyList())
            val original = slots(result)
            put("b", "changed", 2)
            store.apply(screen, spec)
            result = screen.resolve(emptyList(), previous = result)
            assertEquals(1, result.visitedRows)
            assertEquals(1, result.renderedRows)
            assertSame(original, slots(result))
            val button = requireNotNull(original[1].node.value)
            assertEquals("changed", button.attr("label"))
            assertEquals("1", button.attr("index"))
            assertTrue(screen.dispatch(result, button.id, "click"))
            assertEquals("changed", screen.state["picked"]?.text)
            put("b", "again", 3)
            put("a", "also changed", 1)
            store.apply(screen, spec)
            result = screen.resolve(emptyList(), previous = result)
            assertEquals(2, result.visitedRows, "missed revision")
            assertEquals(2, result.renderedRows)
            put("b", "last", 4)
            store.apply(screen, spec)
            screen.set("label", Val.Str("B"))
            result = screen.resolve(emptyList(), previous = result)
            assertEquals(2, result.renderedRows, "shared dependency")
            put("c", "third")
            store.apply(screen, spec)
            result = screen.resolve(emptyList(), previous = result)
            assertEquals(3, result.visitedRows)
            assertEquals(1, result.renderedRows)
        } finally {
            home.deleteRecursively()
        }
    }
}
