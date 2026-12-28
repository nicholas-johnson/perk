package dev.perk.core

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/** The document schema this runtime reads. */
const val DOCUMENT_VERSION = 2

/** One mount per composition. Check on the UI thread when delivering SDK events. */
internal class NativeMount {
    private var active = true
    fun dispose() { active = false }
    fun deliver(event: () -> Unit) {
        if (active) event()
    }
}

/** What a `<DataSource>` has to show. */
sealed class Loaded {
    data class Value(val value: Val) : Loaded()

    /** The request failed. The message is shown beside a Retry button. */
    data class Failed(val message: String) : Loaded()
}

/** A named value with optional text: one argument of a source. */
data class Arg(
    val name: String,
    /** `null` for a value that is `null` or `undefined`. */
    val text: String?,
)

/**
 * One source's answer, for the arguments it was asked with. A source whose
 * arguments have since changed has no entry, and shows as loading.
 */
data class DataEntry(val source: String, val args: List<Arg>, val loaded: Loaded)

/** A `<DataSource>` the screen reached, with the arguments it has now. */
data class SourceRequest(
    val name: String,
    /** `server` or `client`. */
    val load: String,
    val args: List<Arg>,
    val poll: Int? = null,
    val hideStale: Boolean = false,
    val status: String? = null,
    val instance: String = name,
    val debounce: Long = 0,
)

sealed class ResolvedNode {
    data class Text(val text: String) : ResolvedNode()

    /** A widget as it is drawn now. */
    data class Widget(
        /** `Button`, `Text`, and so on. */
        val widget: String,
        /**
         * The widget's position in the document. It is the same from one
         * resolve to the next, so a view keeps its focus and scroll position.
         */
        val id: String,
        /** NativeView values, Map markers, Chart values and picker options keep their JSON types. Other attributes are bare flags or strings. */
        val attrs: Map<String, Json>,
        val style: Map<String, Json>,
        /** The events this widget handles, sorted: `click`, `input`. */
        val on: List<String>,
        /** What a `<Button action>` posts. `null` when it wrote no `fields`. */
        val fields: List<Arg>?,
        val children: List<ResolvedNode>,
    ) : ResolvedNode() {
        /** An attribute's text. A bare attribute has none. */
        fun attr(name: String): String? = attrs[name]?.string

        /** True when the attribute is present at all. */
        fun has(name: String): Boolean = attrs.containsKey(name)

        fun stacks(compact: Boolean, largeText: Boolean): Boolean = has("adaptive") && (compact || largeText)

        fun handles(event: String): Boolean = event in on
    }

    /** A source that has not answered yet. */
    data class Loading(val source: String, val id: String) : ResolvedNode()

    /** A source that failed. */
    data class Failed(val source: String, val message: String, val id: String) : ResolvedNode()
}

/** A handler attached to a resolved widget, with the names around it. */
internal class Bound(val handler: Json, val bindings: List<Pair<String, Val>>,val actionKey:String?=null,val busy:String?=null, val delivery:String = "drop")

/** A screen as it is drawn now. */
class Resolved internal constructor(
    /** Widgets and text, top down. */
    val tree: List<ResolvedNode>,
    /** Every `<DataSource>` the tree reached, sorted by name. */
    val sources: List<SourceRequest>,
    internal val handlers: Map<String, Bound>,
    internal val lists: Map<String, Pair<ResolvedNode.Widget, List<SourceRequest>>> = emptyMap(),
    internal val reusedLists: Int = 0,
    internal val rows: Map<String, Map<String, ResolvedRow>> = emptyMap(),
    internal val reusedRows: Int = 0,
    internal val visitedRows: Int = 0,
    internal val renderedRows: Int = 0,
    val services: List<ResolvedNode.Widget> = emptyList(),
) {
    internal fun handler(id: String): Bound? {
        val start = id.indexOf('[')
        val end = id.indexOf(']')
        if (start >= 0 && end > start) {
            val row = rows[id.substring(0, start)]?.get(id.substring(start + 1, end))
            if (row != null) return row.snapshot.handlers[id]
        }
        return handlers[id]
    }

    companion object {
        val EMPTY = Resolved(emptyList(), emptyList(), emptyMap())
    }
}

class ScreenError(message: String) : Exception(message)

/** The whitespace a template collapses. A no-break space is not in the set. */
internal fun isLayoutSpace(c: Char): Boolean = c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\u000C'

/**
 * Runs of layout whitespace become one space, and the ends are trimmed, as a
 * browser lays out text.
 */
internal fun collapse(run: String): String {
    val out = StringBuilder(run.length)
    var pending = false
    for (c in run) {
        if (isLayoutSpace(c)) {
            pending = out.isNotEmpty()
        } else {
            if (pending) {
                out.append(' ')
                pending = false
            }
            out.append(c)
        }
    }
    return out.toString()
}

/**
 * One screen on the navigation stack: a document, its `$state` and the route
 * parameters it was opened with.
 *
 * A screen as it is when the app arrives at it has every `$state` at its
 * initial value.
 */
class Screen(val document: Json, val params: Map<String, String>) {
    val mediumWidth = document["breakpoints"]?.get("medium")?.number?.toInt() ?: 600
    private val expandedWidth = document["breakpoints"]?.get("expanded")?.number?.toInt() ?: 840
    var state: Map<String, Val>
        private set

    internal val versions = mutableMapOf<String, ListVersion>()
    private val records = mutableMapOf<String, String>()
    internal val mounts = mutableMapOf<String, Any>()

    internal fun initialise(resolved: Resolved): Boolean {
        var changed = false
        fun visit(nodes: List<ResolvedNode>) {
            for (w in nodes.filterIsInstance<ResolvedNode.Widget>()) {
                val record = w.attr("record")
                val bound = resolved.handler(w.id + " input")
                val name = bound?.handler?.get("set")?.string?.let { Scope(state, params, bound.bindings).slot(it) }
                if (w.widget == "TextField" && !record.isNullOrEmpty() && name != null && records[name] != record) {
                    records[name] = record
                    set(name, Val.Str(w.attr("initial").orEmpty()))
                    changed = true
                }
                if (w.children !is IndexedRows) visit(w.children)
            }
        }
        visit(resolved.tree)
        return changed
    }

    internal fun set(name: String, value: Val, version: ListVersion? = null) {
        if (name in state || name in mounts) {
            state = state + (name to value)
            if (version == null) versions.remove(name) else versions[name] = version
        }
    }

    init {
        val v = document["v"]?.number
        if (v != 1.0 && v != DOCUMENT_VERSION.toDouble()) {
            val found = v?.let { Val.numberToString(it) } ?: "none"
            throw ScreenError("this screen is document version $found, and this runtime reads version $DOCUMENT_VERSION")
        }
        val scope = Scope(emptyMap(), params)
        val initial = LinkedHashMap<String, Val>()
        for ((name, expr) in document["state"]?.obj ?: emptyMap()) {
            initial[name] = Evaluate.eval(expr, scope)
        }
        state = initial
    }

    /** The widget tree for the current state and the data loaded so far. */
    fun resolve(data: List<DataEntry>, width: Int = 0, previous: Resolved? = null, changed: Set<String> = emptySet()): Resolved {
        val r = Resolver(this, data, width, previous, changed)
        val viewport = Val.Obj(mapOf(
            "width" to Val.Num(width.toDouble()), "compact" to Val.Bool(width < mediumWidth),
            "medium" to Val.Bool(width in mediumWidth until expandedWidth), "expanded" to Val.Bool(width >= expandedWidth)
        ))
        val tree = r.children(document["tree"], arrayListOf("viewport" to viewport), "")
        for (key in mounts.keys - r.active) {
            if (r.suspended.any { key.substringAfter('@').startsWith(it) }) continue
            mounts.remove(key)
            records.remove(key)
            state = state - key
        }
        for (key in r.active) if (key !in mounts) mounts[key] = Any()
        return Resolved(tree, r.sources.sortedWith { a, b -> compareUtf8(a.name, b.name) }, r.handlers, r.lists, r.reusedLists, r.rows, r.reusedRows, r.visitedRows, r.renderedRows, r.services)
    }

    /**
     * Runs the handler for [event] on the widget [id] of [resolved]. Returns
     * false when that widget has no such handler.
     */
    fun dispatch(resolved: Resolved, id: String, event: String, value: String? = null): Boolean {
        val bound = resolved.handler("$id $event") ?: return false
        var updated = state
        for (step in bound.handler["steps"]?.array ?: listOf(bound.handler)) {
            val (name, next) = Evaluate.assign(step, Scope(updated, params, bound.bindings), value) ?: return false
            updated = updated + (name to next)
        }
        for (step in bound.handler["steps"]?.array ?: listOf(bound.handler)) {
            step["set"]?.string?.let(versions::remove)
        }
        state = updated
        return true
    }
}

/** Orders two strings by their UTF-8 bytes, which is by code point. */
internal fun compareUtf8(a: String, b: String): Int {
    var i = 0
    var j = 0
    while (i < a.length && j < b.length) {
        val x = a.codePointAt(i)
        val y = b.codePointAt(j)
        if (x != y) return x.compareTo(y)
        i += Character.charCount(x)
        j += Character.charCount(y)
    }
    return (a.length - i).compareTo(b.length - j)
}

// Only the snapshot producer can certify a single-key edit. An owner
// change, skipped revision or full replacement breaks the chain.
internal class ListVersion(val previous: Any? = null, val key: String? = null) {
    val id = Any()
    fun editing(key: String?) = ListVersion(id, key)
}

internal class RowSnapshot(val inputs: List<Json>, val pieces: List<Piece>, val handlers: Map<String, Bound>) {
    private val visible = pieces.filterNot { it is Piece.Text && collapse(it.text).isEmpty() }
    val empty = visible.isEmpty()
    val widget = (visible.singleOrNull() as? Piece.Node)?.node as? ResolvedNode.Widget
}

/** A List item observes its own value, independent of the list identity vector. */
class ResolvedRow internal constructor(initial: RowSnapshot, internal val position: Int) {
    internal var snapshot = initial
        private set
    val id = initial.widget?.id
    private val current = MutableStateFlow(initial.widget)
    val node: StateFlow<ResolvedNode.Widget?> get() = current

    internal fun replace(next: RowSnapshot) {
        snapshot = next
        current.value = next.widget
    }
}

/** A random-access view for snapshot readers. Compose subscribes per slot. */
class IndexedRows internal constructor(
    val slots: List<ResolvedRow>,
    internal var version: Any,
    internal val inputs: List<Json>,
) : AbstractList<ResolvedNode>() {
    override val size get() = slots.size
    override fun get(index: Int): ResolvedNode = requireNotNull(slots[index].node.value)
}

private fun rowKey(key: String) = key.replace("%", "%25").replace("[", "%5B").replace("]", "%5D")

internal sealed class Piece {
    class Text(val text: String) : Piece()

    class Node(val node: ResolvedNode) : Piece()
}

private class Resolver(val screen: Screen, val data: List<DataEntry>, val width: Int, val previous: Resolved?, val changed: Set<String>) {
    val lists = mutableMapOf<String, Pair<ResolvedNode.Widget, List<SourceRequest>>>()
    var reusedLists = 0
    var reusedRows = 0
    var visitedRows = 0
    var renderedRows = 0
    val services = mutableListOf<ResolvedNode.Widget>()
    val rows = mutableMapOf<String, Map<String, ResolvedRow>>()

    // Only cache keyed rows without scoped mounts, presentations or sources.
    private fun rowInputs(node: Json?, excluding: String? = null): List<Json>? {
        val inputs = mutableListOf<Json>(Json.Num(width.toDouble()))
        fun collect(n:Json): Boolean {
            if (n["scope"]!=null || n["source"]!=null || n["widget"]?.string in listOf("Dialog","Disclosure","Sheet","List","Service","Effect","Appearance")) return false
            if (excluding != null && (n["widget"]?.string == "Preference" || n["attrs"]?.get("record") != null)) return false
            n["path"]?.array?.firstOrNull()?.string?.let {
                if (it == excluding) return false
                screen.state[it]?.let { v -> inputs.add(v.json()) }
            }
            return n.array?.all(::collect) ?: n.obj?.values?.all(::collect) ?: true
        }
        return if(node!=null && collect(node)) inputs else null
    }
    private fun depends(node: Json): Boolean {
        if (node["scope"] != null || node["widget"]?.string in listOf("Sheet","Dialog","Disclosure","Service","Effect","Appearance") || node["path"]?.array?.firstOrNull()?.string in changed) return true
        return node.array?.any(::depends) == true || node.obj?.values?.any(::depends) == true
    }
    val sources = ArrayList<SourceRequest>()
    val active = mutableSetOf<String>()
    val suspended = mutableListOf<String>()
    val handlers = HashMap<String, Bound>()

    fun eval(expr: Json?, bindings: List<Pair<String, Val>>): Val = Evaluate.eval(expr, Scope(screen.state, screen.params, bindings))

    /** The entries of `args` and `fields`, each with its text. */
    fun pairs(entries: Json?, bindings: List<Pair<String, Val>>): List<Arg> =
        (entries?.array ?: emptyList()).map { entry ->
            val v = eval(entry["value"], bindings)
            Arg(entry["name"]?.string ?: "", if (v === Val.Null || v === Val.Undefined) null else v.text)
        }

    /** Resolves a list of nodes and joins the text between widgets. */
    fun children(nodes: Json?, bindings: ArrayList<Pair<String, Val>>, prefix: String): List<ResolvedNode> {
        val pieces = ArrayList<Piece>()
        nodes(nodes, bindings, prefix, pieces)
        val out = ArrayList<ResolvedNode>()
        val run = StringBuilder()
        fun flush() {
            val text = collapse(run.toString())
            if (text.isNotEmpty()) out.add(ResolvedNode.Text(text))
            run.setLength(0)
        }
        for (piece in pieces) {
            when (piece) {
                is Piece.Text -> run.append(piece.text)
                is Piece.Node -> {
                    flush()
                    out.add(piece.node)
                }
            }
        }
        flush()
        return out
    }

    private fun nodes(nodes: Json?, bindings: ArrayList<Pair<String, Val>>, prefix: String, out: ArrayList<Piece>) {
        for ((i, node) in (nodes?.array ?: emptyList()).withIndex()) {
            node(node, bindings, if (prefix.isEmpty()) "$i" else "$prefix.$i", out)
        }
    }

    private fun node(node: Json, bindings: ArrayList<Pair<String, Val>>, path: String, out: ArrayList<Piece>) {
        val text = node["text"]?.string
        val expr = node["expr"]
        val arms = node["if"]?.array
        val list = node["each"]
        val source = node["source"]?.string
        val widget = node["widget"]?.string
        val locals = node["scope"]?.array
        if (locals != null) {
            val depth = bindings.size
            for (name in locals.mapNotNull { it.string }) {
                val key = "$name@$path"
                active.add(key)
                bindings.add("@$name" to Val.Str(key))
            }
            nodes(node["children"], bindings, path, out)
            while (bindings.size > depth) bindings.removeAt(bindings.size - 1)
        } else if (text != null) {
            out.add(Piece.Text(text))
        } else if (expr != null) {
            out.add(Piece.Text(eval(expr, bindings).text))
        } else if (arms != null) {
            for ((n, arm) in arms.withIndex()) {
                if (eval(arm["when"], bindings).truthy) {
                    nodes(arm["then"], bindings, "$path:$n", out)
                    return
                }
            }
            node["else"]?.let { nodes(it, bindings, "$path:${arms.size}", out) }
        } else if (list != null) {
            val items = (eval(list, bindings) as? Val.Arr)?.items ?: return
            val depth = bindings.size
            val seen = mutableSetOf<String>()
            val inputs = if(depth==1 && node["key"]?.isNull==false) rowInputs(node["body"]) else null
            val cache = mutableMapOf<String, ResolvedRow>()
            if (inputs != null) rows[path] = cache
            for ((n, item) in items.withIndex()) {
                visitedRows++
                bindings.add((node["item"]?.string ?: "") to item)
                node["index"]?.string?.let { bindings.add(it to Val.Num(n.toDouble())) }
                val k = node["key"]
                val key = rowKey(if (k != null && !k.isNull) eval(k, bindings).text else "$n")
                bindings.add("#" to Val.Str(key))
                if (key.isEmpty()) out.add(Piece.Text("Missing row key"))
                else if (seen.add(key)) {
                    if (inputs == null) {
                        renderedRows++
                        nodes(node["body"], bindings, "$path[$key]", out)
                    } else {
                        val slot = resolveRow(node, path, key, item, n, inputs, bindings)
                        cache[key] = slot
                        out.addAll(slot.snapshot.pieces)
                    }
                }
                else out.add(Piece.Text("Duplicate row key: $key"))
                while (bindings.size > depth) bindings.removeAt(bindings.size - 1)
            }
        } else if (source != null) {
            val args = pairs(node["args"], bindings)
            val scope = Scope(screen.state, screen.params, bindings)
            val target = scope.instance(node["instance"]?.string ?: source)
            val loaded = data.firstOrNull { it.source == target && it.args == args }?.loaded
            bindings.add((node["bind"]?.string ?: "data") to ((loaded as? Loaded.Value)?.value ?: Val.Undefined))
            val period = node["poll"]?.let { it.number ?: (eval(it, bindings) as? Val.Num)?.value }
            val poll = period?.takeIf { it in 1.0..86400.0 && it % 1.0 == 0.0 }?.toInt()
            sources.add(SourceRequest(source, node["load"]?.string ?: "server", args, poll,
                node["hideStale"]?.bool == true, node["status"]?.string?.let(scope::slot), target, node["debounce"]?.number?.toLong() ?: 0))
            if (loaded !is Loaded.Value) suspended.add("$path.")
            when (loaded) {
                is Loaded.Value -> nodes(node["children"], bindings, path, out)
                is Loaded.Failed -> out.add(Piece.Node(ResolvedNode.Failed(target, loaded.message, path)))
                null -> out.add(Piece.Node(ResolvedNode.Loading(target, path)))
            }
            bindings.removeAt(bindings.size - 1)
        } else if (widget != null) {
            val cacheable = widget == "List" && bindings.none { it.first == "#" || it.first.startsWith("@") }
            val prior = previous?.lists?.get(path)
            if (cacheable && previous != null && prior != null && changed.isNotEmpty() && !depends(node) &&
                previous.sources.containsAll(sources)) {
                reusedLists++
                for ((group,items) in previous.rows) if (group.startsWith("$path.")) rows[group] = items
                lists[path] = prior
                for ((id, handler) in previous.handlers) if (id.startsWith("$path.") || id.startsWith("$path ")) handlers[id] = handler
                sources.addAll(prior.second)
                out.add(Piece.Node(prior.first))
                return
            }
            val count = sources.size
            var resolved = widget(widget, node, bindings, path)
            // Preserve the very same List instance for Compose on a row notification.
            if (resolved.children is IndexedRows && prior?.first?.children === resolved.children &&
                prior.first == resolved) resolved = prior.first
            if (cacheable) lists[path] = resolved to sources.drop(count)
            if (widget in listOf("Service","Effect","Appearance")) services.add(resolved)
            else out.add(Piece.Node(resolved))
        }
    }

    private fun resolveRow(loop: Json, path: String, key: String, item: Val, index: Int,
                           inputs: List<Json>, bindings: ArrayList<Pair<String, Val>>): ResolvedRow {
        val values = inputs + item.json() + (if (loop["index"]?.string != null) Json.Num(index.toDouble()) else Json.Null)
        val prior = previous?.rows?.get(path)?.get(key)?.snapshot
        if (prior != null && prior.inputs == values) {
            reusedRows++
            return ResolvedRow(prior, index)
        }
        renderedRows++
        val renderer = Resolver(screen, data, width, null, emptySet())
        val pieces = ArrayList<Piece>()
        renderer.nodes(loop["body"], bindings, "$path[$key]", pieces)
        return ResolvedRow(RowSnapshot(values, pieces, renderer.handlers), index)
    }

    // A direct keyed loop may sit beside empty groups (e.g. sync conflicts).
    // Recheck membership and shared inputs before reusing its identity vector.
    private fun indexedList(node: Json, bindings: ArrayList<Pair<String, Val>>, path: String): List<ResolvedNode>? {
        if (bindings.size != 1) return null
        var candidate: Pair<String, Json>? = null
        for ((i, child) in node["children"]?.array?.withIndex() ?: return null) {
            if (child["text"]?.string?.let { collapse(it).isEmpty() } == true) continue
            val expr = child["each"] ?: return null
            val items = (eval(expr, bindings) as? Val.Arr)?.items ?: return null
            if (items.isEmpty()) continue
            if (candidate != null) return null
            candidate = "$path.$i" to child
        }
        val (group, loop) = candidate ?: return null
        val name = loop["each"]?.get("path")?.array?.singleOrNull()?.string ?: return null
        val version = screen.versions[name] ?: return null
        val itemName = loop["item"]?.string ?: return null
        if (loop["key"]?.get("path")?.array != listOf(Json.Str(itemName), Json.Str("id"))) return null
        val items = (screen.state[name] as? Val.Arr)?.items ?: return null
        val inputs = rowInputs(loop["body"], name) ?: return null
        val prior = previous?.lists?.get(path)?.first?.children as? IndexedRows
        val cached = previous?.rows?.get(group)
        if (cached != null && prior != null && cached.size == items.size && prior.inputs == inputs) {
            if (prior.version === version.id) {
                reusedLists++
                rows[group] = cached
                return prior
            }
            val key = version.key?.let(::rowKey)
            val slot = key?.let(cached::get)
            if (prior.version === version.previous && slot?.id != null && items[slot.position].get("id").text == version.key) {
                visitedRows++
                val item = items[slot.position]
                val scope = ArrayList(bindings)
                scope.add(itemName to item)
                loop["index"]?.string?.let { scope.add(it to Val.Num(slot.position.toDouble())) }
                scope.add("#" to Val.Str(key))
                val next = resolveRow(loop, group, key, item, slot.position, inputs, scope)
                if (next.id == slot.id) {
                    slot.replace(next.snapshot)
                    rows[group] = cached
                    prior.version = version.id
                    return prior
                }
            }
        }
        val flat = children(node["children"], bindings, path)
        val current = rows[group] ?: return flat
        // The loop populated this insertion-ordered map in document order.
        return if (current.size == items.size && current.values.all { it.id != null || it.snapshot.empty })
            IndexedRows(current.values.filter { it.id != null }, version.id, inputs) else flat
    }

    private fun widget(widget: String, node: Json, bindings: ArrayList<Pair<String, Val>>, path: String): ResolvedNode.Widget {
        val attrs = LinkedHashMap<String, Json>()
        for ((name, value) in node["attrs"]?.obj ?: emptyMap()) {
            val parts = value["parts"]?.array
            if (value == Json.Bool(true)) {
                attrs[name] = Json.Bool(true)
            } else if (parts != null) {
                val s = StringBuilder()
                for (part in parts) {
                    s.append(part["text"]?.string ?: eval(part["expr"], bindings).text)
                }
                attrs[name] = Json.Str(s.toString())
            } else {
                val v = eval(value, bindings)
                if (widget == "Preference" && name == "value") {
                    attrs[name] = Json.Str(v.text)
                    continue
                }
                if (name == "markers" || name == "values" || name == "commands") { attrs[name] = v.json(); continue }
                if ((name == "options" || name == "labels") && v is Val.Arr && v.items.all { it is Val.Str } &&
                    widget in setOf("Picker", "SegmentedControl", "RadioGroup", "Chart")) {
                    attrs[name] = Json.Arr(v.items.map { Json.Str(it.text) })
                    continue
                }
                if ((widget == "NativeView" || widget == "Service") && name.startsWith("value-")) {
                    when (v) {
                        is Val.Num -> if (v.value.isFinite()) attrs[name] = Json.Num(v.value)
                        is Val.Str -> attrs[name] = Json.Str(v.value)
                        is Val.Bool -> attrs[name] = Json.Bool(v.value)
                        is Val.Arr, is Val.Obj -> attrs[name] = v.json()
                        else -> Unit
                    }
                    continue
                }
                when {
                    v === Val.Null || v === Val.Undefined || v == Val.Bool(false) -> {}
                    v == Val.Bool(true) -> attrs[name] = Json.Bool(true)
                    else -> attrs[name] = Json.Str(v.text)
                }
            }
        }

        for ((key, schema) in node["propTypes"]?.obj.orEmpty()) {
            val invalid = schema.invalidPath(attrs[key], key) ?: continue
            attrs["invalidProperty"] = Json.Str(invalid)
            break
        }

        // Rules that name only the widget, then rules that name its class.
        val cls = attrs["class"]?.string
        val style = LinkedHashMap<String, Json>()
        val rules = node["localStyle"]?.array ?: screen.document["style"]?.array ?: emptyList()
        for (withClass in listOf(false, true)) {
            for (rule in rules) {
                if (rule["widget"]?.string != widget) continue
                if ((rule["minWidth"]?.number ?: 0.0) > width) continue
                val ruleClass = rule["class"]?.string
                val applies = if (withClass) cls != null && ruleClass == cls else ruleClass == null
                if (applies) {
                    for ((k, v) in rule["decls"]?.obj ?: emptyMap()) style[k] = v
                }
            }
        }

        val on = ArrayList<String>()
        for ((event, handler) in node["on"]?.obj ?: emptyMap()) {
            on.add(event)
            handlers["$path $event"] = Bound(handler, bindings.toList(),attrs["key"]?.string,attrs["busy"]?.string?.let {Scope(screen.state,screen.params,bindings).slot(it)}, attrs["delivery"]?.string ?: if (widget in listOf("Service","Effect","WebView")) "queue" else "drop")
        }
        on.sort()

        if ("command" in attrs) {
            attrs["body"] = Json.Obj(node["fields"]?.array.orEmpty().associate {
                it["name"]?.string.orEmpty() to eval(it["value"], bindings).json()
            })
        }
        // A form has no way to send `null`, so such a field is left out.
        val fields = if (node["fields"] != null) pairs(node["fields"], bindings).filter { it.text != null } else null
        val scope = Scope(screen.state, screen.params, bindings)
        for (key in listOf("refresh", "invalidate", "more", "result", "reset")) {
            attrs[key]?.string?.let { attrs[key] = Json.Str(if (key == "result" || key == "reset") scope.slot(it) else scope.instance(it)) }
        }
        val hidden = widget in setOf("Sheet", "Dialog", "Disclosure") && "open" !in attrs
        val editor = !hidden && widget in setOf("Sheet", "Dialog", "Disclosure")
        if (editor) {
            val key = "\$editor@$path"
            active.add(key)
            bindings.add("@\$editor" to Val.Str(key))
        }
        if ("command" in attrs) bindings.lastOrNull { it.first == "@\$editor" }?.let { attrs["\$owner"] = it.second.json() }
        val children = if (hidden) emptyList() else
            (if (widget == "List") indexedList(node, bindings, path) else null) ?: children(node["children"], bindings, path)
        if (editor) bindings.removeAt(bindings.lastIndex)
        return ResolvedNode.Widget(widget, path, attrs, style, on, fields, children)
    }
}
