package dev.perk.core

import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue
import kotlin.test.fail

/**
 * The vectors in `crates/perk-cli/native/vectors` are written by the Rust
 * reference evaluator (`crates/perk-native-spec`). This runtime must give
 * the same answer for every case in them.
 */
class VectorTest {
    private fun load(name: String): Json {
        val json = Json.parse(File(System.getProperty("perk.vectors"), name).readText(Charsets.UTF_8))
        assertEquals(1.0, json["v"]?.number, "$name is for another version of the document")
        return json
    }

    /**
     * A value from a vector file. JSON cannot hold `undefined`, `NaN` or the
     * infinities, so a vector writes those as tagged objects.
     */
    private fun fromTagged(j: Json): Val = when (j) {
        is Json.Obj -> {
            val tag = j["\$num"]
            when {
                j.fields.size == 1 && j["\$undefined"] != null -> Val.Undefined
                j.fields.size == 1 && tag != null -> Val.Num(
                    when (tag.string) {
                        "Infinity" -> Double.POSITIVE_INFINITY
                        "-Infinity" -> Double.NEGATIVE_INFINITY
                        else -> Double.NaN
                    },
                )
                else -> Val.Obj(j.fields.mapValues { fromTagged(it.value) })
            }
        }
        is Json.Arr -> Val.Arr(j.items.map { fromTagged(it) })
        else -> Val.of(j)
    }

    private fun toTagged(v: Val): Json = when (v) {
        Val.Undefined -> Json.Obj(mapOf("\$undefined" to Json.Bool(true)))
        Val.Null -> Json.Null
        is Val.Bool -> Json.Bool(v.value)
        is Val.Num -> when {
            v.value.isNaN() -> Json.Obj(mapOf("\$num" to Json.Str("NaN")))
            v.value.isInfinite() -> Json.Obj(mapOf("\$num" to Json.Str(if (v.value > 0) "Infinity" else "-Infinity")))
            else -> Json.Num(v.value)
        }
        is Val.Str -> Json.Str(v.value)
        is Val.Arr -> Json.Arr(v.items.map { toTagged(it) })
        is Val.Obj -> Json.Obj(v.fields.mapValues { toTagged(it.value) })
    }

    /** Equality by value: `-0` is `0`, and an object's field order is not compared. */
    private fun same(a: Json?, b: Json?): Boolean = when {
        a is Json.Num && b is Json.Num -> a.value == b.value
        a is Json.Arr && b is Json.Arr -> a.items.size == b.items.size && a.items.indices.all { same(a.items[it], b.items[it]) }
        a is Json.Obj && b is Json.Obj -> a.fields.size == b.fields.size && a.fields.all { (k, v) -> b.fields.containsKey(k) && same(v, b.fields[k]) }
        else -> a == b
    }

    private fun scope(tagged: Json?) = Scope((tagged?.obj ?: emptyMap()).mapValues { fromTagged(it.value) }, emptyMap())

    private fun args(j: Json?): List<Arg> = (j?.array ?: emptyList()).map { Arg(it.array!![0].string!!, it.array!![1].string) }

    private fun fields(j: Json?): List<Field> = (j?.array ?: emptyList()).map { Field(it.array!![0].string!!, it.array!![1].string!!) }

    private fun argsJson(args: List<Arg>): Json = Json.Arr(args.map { Json.Arr(listOf(Json.Str(it.name), it.text?.let { t -> Json.Str(t) } ?: Json.Null)) })

    private fun fieldsJson(fields: List<Field>): Json = Json.Arr(fields.map { Json.Arr(listOf(Json.Str(it.name), Json.Str(it.value))) })

    private fun json(node: ResolvedNode): Json = when (node) {
        is ResolvedNode.Text -> Json.Obj(mapOf("text" to Json.Str(node.text)))
        is ResolvedNode.Loading -> Json.Obj(mapOf("loading" to Json.Str(node.source), "id" to Json.Str(node.id)))
        is ResolvedNode.Failed -> Json.Obj(mapOf("error" to Json.Str(node.source), "message" to Json.Str(node.message), "id" to Json.Str(node.id)))
        is ResolvedNode.Widget -> {
            val out = linkedMapOf<String, Json>(
                "widget" to Json.Str(node.widget),
                "id" to Json.Str(node.id),
                "attrs" to Json.Obj(node.attrs),
                "style" to Json.Obj(node.style),
                "on" to Json.Arr(node.on.map { Json.Str(it) }),
                "children" to Json.Arr(node.children.map { json(it) }),
            )
            node.fields?.let { out["fields"] = argsJson(it) }
            Json.Obj(out)
        }
    }

    private fun json(resolved: Resolved): Json = Json.Obj(
        mapOf(
            "tree" to Json.Arr(resolved.tree.map { json(it) }),
            "sources" to Json.Arr(resolved.sources.map { r ->
                val o = mutableMapOf("name" to Json.Str(r.name), "load" to Json.Str(r.load), "args" to argsJson(r.args))
                if (r.instance != r.name) o["instance"] = Json.Str(r.instance)
                r.status?.let { o["status"] = Json.Str(it) }
                r.poll?.let { o["poll"] = Json.Num(it.toDouble()) }
                if (r.hideStale) o["hideStale"] = Json.Bool(true)
                Json.Obj(o)
            }),
        ),
    )

    private fun json(target: Target, routes: List<Route>): Json = when (target) {
        is Target.Screen -> Json.Obj(
            mapOf("kind" to Json.Str("screen"), "route" to Json.Str(routes[target.route].path), "path" to Json.Str(target.path), "params" to fieldsJson(target.params), "query" to fieldsJson(target.query)),
        )
        is Target.Web -> Json.Obj(mapOf("kind" to Json.Str("web"), "url" to Json.Str(target.url)))
        is Target.External -> Json.Obj(mapOf("kind" to Json.Str("external"), "url" to Json.Str(target.url)))
        Target.None -> Json.Obj(mapOf("kind" to Json.Str("none")))
    }

    /** Where two resolved nodes first differ, for a failure message. */
    private fun firstDifference(got: Json?, want: Json?, at: String): String {
        if (got is Json.Obj && want is Json.Obj) {
            for (key in (got.fields.keys + want.fields.keys).sorted()) {
                if (!got.fields.containsKey(key) || !want.fields.containsKey(key)) return "$at.$key: present on one side only"
                if (!same(got[key], want[key])) return firstDifference(got[key], want[key], "$at.$key")
            }
        }
        if (got is Json.Arr && want is Json.Arr) {
            if (got.items.size != want.items.size) return "$at: ${got.items.size} items, expected ${want.items.size}"
            for (i in got.items.indices) {
                if (!same(got.items[i], want.items[i])) return firstDifference(got.items[i], want.items[i], "$at[$i]")
            }
        }
        return "$at: $got, expected $want"
    }

    @Test
    fun expressions() {
        val cases = load("expressions.json")["cases"]!!.array!!
        assertTrue(cases.size > 300)
        for (c in cases) {
            val value = Evaluate.eval(c["expr"], scope(c["scope"]))
            val label = "`${c["source"]?.string}` with ${c["scope"]}"
            assertTrue(same(toTagged(value), c["value"]), "$label: value is ${toTagged(value)}, expected ${c["value"]}")
            assertEquals(c["text"]?.string, value.text, "$label: text")
            assertEquals(c["truthy"]?.bool, value.truthy, "$label: truthiness")
        }
    }

    @Test
    fun handlers() {
        val cases = load("handlers.json")["cases"]!!.array!!
        assertTrue(cases.size > 200)
        for (c in cases) {
            val label = "`${c["source"]?.string}` with ${c["state"]} and value ${c["value"]}"
            val (name, after) = Evaluate.assign(c["handler"]!!, scope(c["state"]), c["value"]?.string) ?: fail("$label: the handler did not run")
            assertEquals(c["set"]?.string, name, label)
            assertTrue(same(toTagged(after), c["after"]), "$label: leaves ${toTagged(after)}, expected ${c["after"]}")
        }
    }

    @Test
    fun disposedNativeMountIgnoresLateSDKResults() {
        val doc = load("screens.json")["cases"]!!.array!!.first { it["name"]?.string == "extension" }["document"]!!
        val screen = Screen(doc, emptyMap())
        val resolved = screen.resolve(emptyList())
        val root = resolved.tree.first() as ResolvedNode.Widget
        val row = root.children.first() as ResolvedNode.Widget
        val dial = row.children.first() as ResolvedNode.Widget
        val mount = NativeMount()
        fun status(value: String) = mount.deliver {
            assertTrue(screen.dispatch(resolved, dial.id, "status", value))
        }
        status("Location permission denied")
        assertEquals(Val.Str("Location permission denied"), screen.state["status"])
        mount.dispose()
        status("Ready")
        assertEquals(Val.Str("Location permission denied"), screen.state["status"])
    }

    @Test
    fun adaptiveRowRetainsTypedStateAcrossSizeChanges() {
        val doc = load("screens.json")["cases"]!!.array!!.first { it["name"]?.string == "extension" }["document"]!!
        val screen = Screen(doc, emptyMap())
        val resolved = screen.resolve(emptyList())
        val root = resolved.tree.first() as ResolvedNode.Widget
        val row = root.children.first() as ResolvedNode.Widget
        val dial = row.children.first() as ResolvedNode.Widget
        assertEquals(false, screen.dispatch(resolved, dial.id, "change", "NaN"))
        assertTrue(screen.dispatch(resolved, dial.id, "change", "3"))
        for ((compact, large, vertical) in listOf(Triple(true, false, true), Triple(false, false, false), Triple(false, true, true), Triple(true, false, true))) {
            val current = screen.resolve(emptyList()).tree.first() as ResolvedNode.Widget
            val line = current.children.first() as ResolvedNode.Widget
            val next = line.children.first() as ResolvedNode.Widget
            assertEquals(vertical, line.stacks(compact, large))
            assertEquals(false, current.stacks(compact, large))
            assertEquals(dial.id, next.id)
            assertEquals(5.0, next.attrs["value-count"]?.number)
        }
    }

    @Test
    fun responsiveScreen() {
        checkResponsive("responsive.json", 600, 840)
        checkResponsive("responsive-custom.json", 640, 1024)
    }

    private fun checkResponsive(file: String, medium: Int, expanded: Int) {
        val screen = Screen(load(file), emptyMap())
        assertTrue(screen.dispatch(screen.resolve(emptyList(), 390), "0.0.0.0", "click"))
        for ((width, gap, count) in listOf(
            Triple(medium - 1, 8, 1), Triple(medium, 16, 1),
            Triple(expanded - 1, 16, 1), Triple(expanded, 24, 2), Triple(390, 8, 1)
        )) {
            val root = screen.resolve(emptyList(), width).tree.first() as ResolvedNode.Widget
            val split = root.children.first() as ResolvedNode.Widget
            val detail = split.children.last() as ResolvedNode.Widget
            assertEquals(gap.toDouble(), root.style["gap"]?.number)
            assertEquals(if (gap == 8) "narrow" else if (gap == 16) "middle" else "wide", root.attr("title"))
            assertTrue(split.has("open"))
            assertEquals(count, detail.children.size)
        }
        assertTrue(screen.dispatch(screen.resolve(emptyList(), 390), "0.0", "input", "false"))
        assertEquals(Val.Bool(false), screen.state["shown"])
    }

    @Test
    fun screens() {
        val cases = load("screens.json")["cases"]!!.array!!
        assertTrue(cases.size >= 6)
        for (c in cases) {
            val name = c["name"]?.string
            val params = (c["params"]?.obj ?: emptyMap()).mapValues { it.value.string ?: "" }
            val screen = Screen(c["document"]!!, params)
            var data: List<DataEntry> = emptyList()
            var resolved = screen.resolve(data)
            for ((n, step) in c["steps"]!!.array!!.withIndex()) {
                val label = "$name, step $n (${step["do"]?.string})"
                when (step["do"]?.string) {
                    "open" -> {}
                    "data" -> data = step["data"]!!.array!!.map { entry ->
                        val message = entry["error"]?.string
                        val loaded = if (message != null) Loaded.Failed(message) else Loaded.Value(fromTagged(entry["value"] ?: Json.Null))
                        DataEntry(entry["source"]!!.string!!, args(entry["args"]), loaded)
                    }
                    "event" -> assertTrue(screen.dispatch(resolved, step["id"]!!.string!!, step["event"]!!.string!!, step["value"]?.string), "$label: no handler on ${step["id"]}")
                    else -> fail("$label: unknown step")
                }
                resolved = screen.resolve(data)
                val state = Json.Obj(screen.state.mapValues { toTagged(it.value) })
                assertTrue(same(state, step["state"]), "$label: state is $state, expected ${step["state"]}")
                val got = json(resolved)
                val want = step["resolved"]
                if (!same(got, want)) fail("$label: " + firstDifference(got, want, "resolved"))
            }
        }
    }

    private fun routes(j: Json?): List<Route> = (j?.array ?: emptyList()).map { r ->
        Route(r["path"]!!.string!!, r["params"]!!.array!!.mapNotNull { it.string }, r["optional"]!!.array!!.mapNotNull { it.string })
    }

    @Test
    fun routes() {
        val file = load("routes.json")
        val plain = routes(file["routes"])
        val withRest = routes(file["routes_with_rest"])
        val targets = file["targets"]!!.array!!
        assertTrue(targets.size > 40)
        for (t in targets) {
            val current = t["current"]!!.string!!
            val href = t["href"]!!.string!!
            val got = json(Routes.target(plain, current, href), plain)
            assertTrue(same(got, t["target"]), "`$href` from $current: $got, expected ${t["target"]}")
            val gotRest = json(Routes.target(withRest, current, href), withRest)
            assertTrue(same(gotRest, t["with_rest"]), "`$href` from $current, with a catch-all: $gotRest, expected ${t["with_rest"]}")
        }
        for (q in file["queries"]!!.array!!) {
            val raw = q["raw"]!!.string!!
            val got = fieldsJson(Routes.parseQuery(raw))
            assertTrue(same(got, q["pairs"]), "query `$raw`: $got, expected ${q["pairs"]}")
        }
        for (e in file["encoded"]!!.array!!) {
            assertEquals(e["text"]?.string, Routes.formEncode(fields(e["pairs"])), "encoding ${e["pairs"]}")
        }
        for (d in file["data_urls"]!!.array!!) {
            val s = d["source"]?.takeIf { !it.isNull }
            val source = s?.let { SourceRequest(it["name"]!!.string!!, "client", args(it["args"])) }
            assertEquals(d["url"]?.string, Routes.dataUrl(d["path"]!!.string!!, fields(d["query"]), source), "data URL for ${d["path"]}")
        }
    }

    @Test
    fun aDocumentFromAnotherVersionIsRefused() {
        val error = assertFailsWith<ScreenError> { Screen(Json.parse("""{"v":3,"state":{},"style":[],"tree":[]}"""), emptyMap()) }
        assertTrue(error.message!!.contains("version 3"), error.message)
        assertFailsWith<ScreenError> { Screen(Json.parse("""{"state":{},"tree":[]}"""), emptyMap()) }
    }

    @Test
    fun jsonReadsEscapesAndSurrogatePairs() {
        val j = Json.parse("""{"a":"line\nbreak \u00e9 \ud83d\ude00 \"q\" \\ \/","n":[1,-2.5,1e3,0.1]}""")
        assertEquals("line\nbreak é 😀 \"q\" \\ /", j["a"]?.string)
        assertEquals(Json.Arr(listOf(Json.Num(1.0), Json.Num(-2.5), Json.Num(1000.0), Json.Num(0.1))), j["n"])
        assertFailsWith<Json.ParseError> { Json.parse("{\"a\":1,}") }
        assertFailsWith<Json.ParseError> { Json.parse("[1 2]") }
        assertFailsWith<Json.ParseError> { Json.parse("{} x") }
    }
}
