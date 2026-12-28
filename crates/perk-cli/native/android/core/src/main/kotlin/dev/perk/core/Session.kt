package dev.perk.core

import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.Job
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.isActive

/**
 * One screen on the navigation stack while the app runs: its `$state`, the
 * data its sources loaded, and the widget tree those two resolve to.
 *
 * Arriving at a screen starts it from its initial `$state` and loads its
 * data again. Nothing is kept from an earlier visit.
 *
 * Every method is called on the main thread.
 */
class ScreenSession internal constructor(
    private val document: Json?,
    /** The path this screen was opened with, such as `/blog/first`. */
    val path: String,
    private val params: Map<String, String>,
    val query: List<Field>,
    private val client: Client,
    private val app: AppModel?,
    private val scope: CoroutineScope,
) {
    /** Optional confirmation before navigating away from a live control. */
    var confirmLeave: ((() -> Unit) -> Unit)? = null

    fun beforeLeaving(discarding: Boolean = true, proceed: () -> Unit) {
        val root = view.value.resolved.tree.firstOrNull() as? ResolvedNode.Widget
        if (discarding && root?.has("confirmLeave") == true && app != null) {
            app.askBeforeLeaving {
                if (app.view.value.stack.lastOrNull() === this) confirmLeave?.invoke(proceed) ?: proceed()
            }
        } else confirmLeave?.invoke(proceed) ?: proceed()
    }

    sealed class Phase {
        /** The `load="server"` sources are on their way. Nothing is drawn yet. */
        object Loading : Phase()

        object Ready : Phase()

        /** The first load failed. The screen offers Retry. */
        data class Failed(val message: String) : Phase()

        /** The server has nothing at this path, or the app has no such screen. */
        object NotFound : Phase()
    }

    /** What the screen shows now. */
    data class View(
        val phase: Phase,
        val resolved: Resolved,
        /** True while a `<Button action>` on this screen waits for its answer. */
        val posting: Boolean,
        val pageError: String? = null,
    ) {
        /** The `<Screen title>`, for the top bar. */
        val title: String?
            get() = resolved.tree.firstNotNullOfOrNull { node -> (node as? ResolvedNode.Widget)?.takeIf { it.widget == "Screen" } }?.attr("title")
    }

    val id: String = UUID.randomUUID().toString()

    /**
     * True when the document holds a `<List>`, a `<Scroll>`, a `<WebView>`,
     * or an `<Image zoom>`, which need a bounded screen. Otherwise the
     * screen scrolls as a whole.
     */
    val scrollsItself: Boolean

    /** True when the document holds a `<List>`. */
    val holdsList: Boolean

    /** True when the document has a `<DataSource>`, so there is something to load again. */
    val loadsData: Boolean

    private val hasServerSources: Boolean
    private val hasInitialFields: Boolean
    private var screen: Screen? = null
    private var entries = ArrayList<DataEntry>()

    /** Server sources that arrived and have not met their `<DataSource>` yet. */
    private var arrived = HashMap<String, Json>()
    private data class Reader(val ticket: Any, val request: SourceRequest, val share: Boolean)
    private val readers = mutableMapOf<String, Reader>()
    private var periods = emptyMap<String, Int>()
    private val inFlight = mutableMapOf<String, Job>()

    /** Counts loads, so an answer to an earlier load is dropped. */
    private var generation = 0
    private var paused = false
    private val polling = mutableMapOf<String, Job>()
    private val refreshing = mutableSetOf<String>()

    private val collections = mutableMapOf<String,LocalCollection>()
    private val staged = mutableMapOf<String, StagedFile>()
    val listPositions = mutableMapOf<String, Pair<String, Int>>()
    private var sharedLoaded = false

    val screenServices = ServiceStore()
    private val subscriptions = ServiceRegistry()
    private val deliveries = mutableMapOf<String, Job>()
    private var serviceGeneration = 0
    fun updateServices() {
        if (app == null || app.makeService == null || paused || app.view.value.stack.lastOrNull() !== this) return
        subscriptions.update(state.value.resolved.services, this, app, app.serviceForeground && !app.pollingSuspended, scope)
    }
    internal fun closeServices() {
        serviceGeneration++
        subscriptions.close()
        screenServices.reset()
        val previous = deliveries.values.toList()
        deliveries.clear()
        previous.forEach { it.cancel() }
    }
    internal fun suspendScreen() {
        updateServices()
        stopPolling()
        if (document?.get("storage") != null) rebuild()
    }

    internal fun stopPolling() {
        collections.clear()
        sharedLoaded = false
        polling.values.forEach { it.cancel() }
        polling.clear()
        periods = emptyMap()
    }

    private fun schedule(requests: List<SourceRequest>) {
        if (app != null && (app.pollingSuspended || app.view.value.stack.lastOrNull() !== this)) return
        val prior = periods
        // Do not treat a missing initial result as a user pause.
        periods = requests.associate { key(it) to (it.poll ?: if (has(it)) 0 else -1) }
        for (k in polling.keys.filter { periods[it] != prior[it] }) polling.remove(k)?.cancel()
        for (request in requests) {
            val seconds = request.poll ?: continue
            val k = key(request)
            if (seconds <= 0 || k in polling) continue
            polling[k] = scope.launch {
                var resume = prior[k] == 0
                while (isActive && !paused) {
                    if (resume) kotlinx.coroutines.yield() else kotlinx.coroutines.delay(seconds * 1000L)
                    resume = false
                    if (k !in inFlight) refresh(request.instance)
                }
            }
        }
    }

    fun refresh(source: String) {
        val request = state.value.resolved.sources.firstOrNull { it.instance == source }
        arrived.remove(source)
        entries.removeAll { it.source == source && (it.args != request?.args || request.hideStale) }
        if (request == null) { rebuild(); return }
        val k = key(request)
        paged.remove(k)
        detach(k)
        if (paused) entries.removeAll { it.source == source }
        else {
            refreshing.add(k)
            fetch(request)
        }
        rebuild()
    }

    private val state = MutableStateFlow(View(Phase.Loading, Resolved.EMPTY, false))
    val view: StateFlow<View> get() = state

    private var phase: Phase
        get() = state.value.phase
        set(value) {
            state.value = state.value.copy(phase = value)
        }

    internal var posting: Boolean
        get() = state.value.posting
        set(value) {
            state.value = state.value.copy(posting = value)
        }

    init {
        var initialFields = false
        var server = false
        var sources = false
        var scrolls = false
        var list = false
        scan(document?.get("tree")) { node ->
            if (node["source"] != null) {
                sources = true
                if (node["load"]?.string == "server") server = true
            }
            val widget = node["widget"]?.string
            if (widget == "TextField" && node["attrs"]?.get("initial") != null) initialFields = true
            if (widget == "List") list = true
            if (widget == "List" || (widget == "Scroll" && node["attrs"]?.get("horizontal") == null) || widget == "WebView") scrolls = true
            if (widget == "Image" && node["attrs"]?.get("zoom") != null) scrolls = true
        }
        hasInitialFields = initialFields
        hasServerSources = server
        loadsData = sources
        scrollsItself = scrolls
        holdsList = list
        if (document == null) {
            showNotFound()
        } else {
            try {
                screen = Screen(document, params)
            } catch (e: ScreenError) {
                phase = Phase.Failed(e.message ?: "This screen could not be opened.")
            }
        }
    }

    /** Every node of a document, top down. */
    private fun scan(nodes: Json?, visit: (Json) -> Unit) {
        for (node in nodes?.array ?: emptyList()) {
            visit(node)
            scan(node["children"], visit)
            scan(node["body"], visit)
            scan(node["else"], visit)
            for (arm in node["if"]?.array ?: emptyList()) scan(arm["then"], visit)
        }
    }

    /**
     * Loads the screen for the first time. The app calls this once, when the
     * screen is opened.
     */
    fun start() {
        paused = false
        if (screen == null || phase != Phase.Loading) return
        load(resetState = false, quiet = false)
    }

    /** Loads the first data again after it failed. */
    fun retry() {
        if (screen == null || phase !is Phase.Failed) return
        phase = Phase.Loading
        load(resetState = false, quiet = false)
    }

    /**
     * Loads the data again and keeps what is on screen until it arrives.
     * With [resetState], every `$state` goes back to its initial value too,
     * which is what a browser does when a form redirects to its own page.
     */
    fun reload(resetState: Boolean) {
        paused = false
        if (resetState) closeServices() else updateServices()
        if (screen == null) return
        when (phase) {
            Phase.Ready -> load(resetState, quiet = true)
            is Phase.Failed -> retry()
            Phase.Loading, Phase.NotFound -> {}
        }
    }

    /** The same as [reload], for pull-to-refresh: it returns when the data is in. */
    suspend fun refresh() {
        if (screen == null || phase != Phase.Ready) return
        fetch(resetState = false, quiet = true)
    }

    private var loading: Job? = null

    private fun load(resetState: Boolean, quiet: Boolean) {
        loading?.cancel()
        loading = scope.launch { fetch(resetState, quiet) }
    }

    internal fun deactivate() {
        closeServices()
        paused = true
        stopPolling()
        refreshing.clear()
        generation++
        loading?.cancel()
        cancelExcept(emptySet())
        detachPreferences()
    }

    internal fun clearPrivateState() {
        collections.values.forEach { it.lock() }
        deactivate()
        confirmLeave = null
        defaults.clear()
        entries.clear()
        arrived.clear()
        screen = document?.let { Screen(it, params) }
        state.value = View(Phase.Loading, Resolved.EMPTY, false)
    }

    internal fun unauthorized() {
        clearPrivateState()
        phase = Phase.Failed(Failure.Unauthorized.text)
    }

    internal fun resumeScreen() {
        paused = false
        if (phase == Phase.Ready) rebuild() else reload(resetState = false)
    }

    private suspend fun fetch(resetState: Boolean, quiet: Boolean) {
        paged.clear()
        val requests = state.value.resolved.sources
        if (quiet && !resetState && requests.any { it.hideStale || it.status != null || it.poll != null }) {
            for (request in requests) refresh(request.instance)
            inFlight.values.toList().forEach { it.join() }
            return
        }
        stopPolling()
        refreshing.clear()
        cancelExcept(emptySet())
        generation++
        val mine = generation
        var values: Map<String, Json> = emptyMap()
        if (hasServerSources) {
            when (val answer = client.data(path, query)) {
                is Answer.Ok -> {
                    if (mine != generation) return
                    values = answer.value
                }
                is Answer.Failed -> {
                    if (mine != generation) return
                    fail(answer.failure, quiet)
                    return
                }
            }
        }
        if (resetState && document != null) {
            try {
                detachPreferences()
                screen = Screen(document, params)
            } catch (e: ScreenError) {
                // The document opened once, so it opens again.
            }
        }
        entries = ArrayList()

        arrived = HashMap(values)
        phase = Phase.Ready
        rebuild()
    }

    private fun fail(failure: Failure, quiet: Boolean) {
        if (failure === Failure.NotFound) {
            showNotFound()
            return
        }
        if (app != null && app.handle(failure, this)) return
        // A refresh that fails leaves the screen as it was.
        if (!quiet) phase = Phase.Failed(failure.text)
    }

    private fun showNotFound() {
        cancelExcept(emptySet())
        entries = ArrayList()
        arrived = HashMap()
        screen = app?.manifest?.notFound?.let {
            try {
                Screen(it, emptyMap())
            } catch (e: ScreenError) {
                null
            }
        }
        phase = Phase.NotFound
        rebuild()
    }

    private val running = mutableSetOf<String>()
    private val busySlots = mutableMapOf<String,String>()
    private val responses = mutableMapOf<String,Any>()

    internal fun connect(local: LocalCollection, force: Boolean = false) {
        val model = app ?: return
        model.transferChanged()
        local.connect(force, { model.view.value.stack.lastOrNull()?.blocked(it) }) {
            model.transferChanged()
            model.view.value.stack.lastOrNull()?.rebuild()
        }
    }

    private fun blocked(failure: Failure) {
        if (failure === Failure.Unauthorized) app?.lockDevice()
        else app?.handle(failure, this)
    }

    internal suspend fun attachment(name: String, id: String): ByteArray? {
        val store = collections[name] ?: return null
        return store.attachment(id)?.takeIf { collections[name] === store }
    }

    internal suspend fun capture(file:SelectedFile,w:ResolvedNode.Widget):Boolean {
        val name = w.attr("collection") ?: return false
        val store = collections[name] ?: return false
        val id = store.capture(file.bytes) ?: return false
        if (collections[name] !== store) return false
        rebuild()
        send(w.id,"file",id)
        return true
    }

    internal fun staged(handle: String): ByteArray? {
        val item = staged[handle] ?: return null
        return item.bytes.takeIf { item.token == client.tokens.token && item.profile == client.profile }
    }

    internal fun stage(name: String, file: SelectedFile, previous: String?): String? {
        if (file.bytes.isEmpty() || file.bytes.size > 16 * 1024 * 1024) return null
        if (previous != null) staged.remove(previous)
        val id = UUID.randomUUID().toString()
        staged[id] = StagedFile(name, file, client.tokens.token, client.profile)
        rebuild()
        return id
    }

    private suspend fun perform(effect: String, args: List<Json>): Json? {
        val model = app ?: return null
        val target = args.firstOrNull()?.string.orEmpty()
        return when (effect) {
            "lock" -> { model.lockDevice(); null }
            "put", "delete", "resolve", "sync", "read", "query", "cancelTransfer", "retryTransfer", "discardFile" -> {
                val local = collections[target] ?: return outcome("locked")
                val result = local.edit(effect, listOf(Json.Str(local.name)) + args.drop(1))
                if (effect == "query") return result
                rebuild()
                connect(local,true)
                result
            }
            "command" -> when (val answer = client.command(target, args.getOrNull(1) ?: return outcome("invalid"))) {
                is Answer.Ok -> if (answer.value["status"]?.string == null) outcome("unknown") else answer.value
                is Answer.Failed -> if (model.handle(answer.failure, this)) null else outcome("unknown")
            }
            "upload" -> {
                val handle = args.getOrNull(1)?.string ?: return outcome("invalid")
                val item = staged[handle] ?: return outcome("invalid")
                if (item.token != client.tokens.token || item.profile != client.profile) return outcome("invalid")
                val fields = args.getOrNull(2)?.obj.orEmpty().mapNotNull { (key, value) ->
                    (value.string ?: value.number?.toString())?.let { Field(key, it) }
                }
                when (val answer = client.uploadCommand(target, item.name, item.file, fields)) {
                    is Answer.Ok -> if (answer.value["status"]?.string == null) outcome("unknown") else answer.value
                    is Answer.Failed -> if (model.handle(answer.failure, this)) null else outcome("unknown")
                }
            }
            "refresh" -> {
                if (target.isEmpty()) {
                    refresh()
                } else {
                    refresh(target)
                    val request = state.value.resolved.sources.firstOrNull { it.instance == target }
                    if (request != null) inFlight[key(request)]?.join()
                }
                outcome("success")
            }
            "navigate" -> { model.open(target, this); outcome("success") }
            "dispatch" -> subscriptions.dispatch(target, args.last())
            "native" -> model.sessionActions[target]?.invoke(this, args.last()) ?: model.nativeActions[target]?.invoke(args.last()) ?: outcome("unavailable")
            else -> model.deviceAction(effect, args)
        }
    }

    private fun invoke(program: ActionProgram, source: Screen, bound:Bound, id: String) {
        val epoch = client.generation
        val token = client.tokens.token
        val mounts = program.inputs.filter { it.first.startsWith("@") }.associate { it.second.text to source.mounts[it.second.text] }
        val serviceEpoch = serviceGeneration
        val lane = bound.actionKey ?: id
        val prior = deliveries[lane]
        if (bound.delivery == "latest") prior?.cancel()
        val key = if (bound.delivery != "drop") UUID.randomUUID().toString() else bound.actionKey?.let { "key:$it" } ?: program.key + mounts.values.joinToString { System.identityHashCode(it).toString() }
        if (paused || !running.add(key)) return
        bound.busy?.let {
            busySlots[key]=it
            source.set(it,Val.Bool(true))
            rebuild(setOf(it))
        }
        val task = scope.launch(start = if (bound.delivery == "drop") CoroutineStart.UNDISPATCHED else CoroutineStart.LAZY) {
            try {
                if (bound.delivery == "queue") prior?.join()
                program.run(read = {
                    source.takeIf { isActive && serviceEpoch == serviceGeneration && !paused && screen === source &&
                        client.generation == epoch && token == client.tokens.token &&
                        mounts.all { (k, v) -> source.mounts[k] === v } }
                }, write = { name, next -> source.set(name, next); rebuild(setOf(name)) }, effect = ::perform)
            } finally {
                if (deliveries[lane] === coroutineContext[Job]) deliveries.remove(lane)
                running.remove(key)
                busySlots.remove(key)?.let {
                    if (screen===source && it !in busySlots.values) {
                        source.set(it,Val.Bool(false))
                        rebuild(setOf(it))
                    }
                }
            }
        }
        if (bound.delivery != "drop") {
            deliveries[lane] = task
            task.start()
        }
    }

    /** Runs the handler for [event] on the widget [id], and draws the result. */
    fun send(id: String, event: String, value: String? = null) {
        deliver(state.value.resolved, id, event, value)
    }

    fun dismissal(id: String): () -> Unit {
        val source = screen
        val epoch = client.generation
        val token = client.tokens.token
        val serviceEpoch = serviceGeneration
        val key = "$id dismiss"
        val original = state.value.resolved.handler(key) ?: return {}
        val saved = Resolved(emptyList(), emptyList(), mapOf(key to original))
        return {
            scope.launch {
                kotlinx.coroutines.yield()
                val current = state.value.resolved
                if (!paused && serviceEpoch == serviceGeneration && source === screen && app?.view?.value?.stack?.lastOrNull() === this@ScreenSession &&
                    epoch == client.generation && token == client.tokens.token) {
                    deliver(if (current.handler(key) == null) saved else current, id, "dismiss", null)
                }
            }
        }
    }

    private fun deliver(view: Resolved, id: String, event: String, value: String?) {
        val s = screen ?: return
        val bound = view.handler("$id $event") ?: return
        if (bound.handler["run"] != null) {
            ActionProgram.bind(bound, s, value)?.let { invoke(it, s, bound, id) }
        } else if (s.dispatch(view, id, event, value)) {
            val steps = bound.handler["steps"]?.array ?: listOf(bound.handler)
            rebuild(steps.mapNotNull { it["set"]?.string }.toSet())
        }
    }

    /** Loads a source again after it failed. */
    internal fun resetAfterSave(slot: String?): () -> Unit {
        if (slot == null) return {}
        val source = screen ?: return {}
        val initial = source.document["state"]?.get(slot.substringBefore('@')) ?: return {}
        val mount = source.mounts[slot]
        val submitted = source.state[slot]
        return {
            if (screen === source && source.mounts[slot] == mount && source.state[slot] == submitted) {
                source.set(slot, Evaluate.eval(initial, Scope(emptyMap(), params)))
                rebuild()
            }
        }
    }

    suspend fun command(path: String, body: Json, key: String? = null): Json? {
        if (phase != Phase.Ready || paused || posting) return null
        val epoch = client.generation
        val operation = key ?: (path + body.encoded())
        if (!running.add(operation)) return null
        val answer = try { client.command(path, body) } finally { running.remove(operation) }
        if (answer is Answer.Failed && answer.failure === Failure.Unauthorized) {
            app?.handle(answer.failure, this)
            return null
        }
        if (client.generation != epoch || phase != Phase.Ready) return null
        return when (answer) {
            is Answer.Ok -> answer.value
            is Answer.Failed -> if (app?.handle(answer.failure, this) == true) null
                else Json.Obj(mapOf("status" to Json.Str("unknown")))
        }
    }

    fun submit(widget: ResolvedNode.Widget) {
        if (posting || paused) return
        val path = widget.attr("command") ?: return
        val name = widget.attr("result") ?: return
        val body = widget.attrs["body"] ?: return
        scope.launch(start = CoroutineStart.UNDISPATCHED) {
            val slot = widget.attr("\$owner") ?: name
            val mount = screen?.mounts?.get(slot)
            val key = widget.attr("key")?.let { "key:$it" } ?: (path + body.encoded())
            if(key in running) return@launch
            val ticket=Any()
            responses[name]=ticket
            val sourceScreen=screen
            screen?.set(name, Val.Obj(mapOf("status" to Val.Str("submitting"))))
            rebuild()
            val result = command(path, body, key) ?: return@launch
            if (screen!==sourceScreen || responses[name]!==ticket || mount !== screen?.mounts?.get(slot)) return@launch
            screen?.set(name, Val.of(result))
            val source = widget.attr("invalidate")
            if (source != null && result["status"]?.string == "success") refresh(source) else rebuild()
        }
    }

    fun retry(source: String) {
        entries.removeAll { it.source == source && it.loaded is Loaded.Failed }
        rebuild()
    }

    private fun has(request: SourceRequest): Boolean = entries.any { it.source == request.instance && it.args == request.args }

    private fun key(request: SourceRequest): String = Routes.formEncode(listOf(Field("instance", request.instance)) + request.args.map { arg -> Field(arg.name, arg.text?.let { "+" + it } ?: "-") })

    private fun keep(entry: DataEntry) {
        entries.add(entry)
        val same = entries.indices.filter { entries[it].source == entry.source }
        if (same.size > KEPT_PER_SOURCE) entries.removeAt(same[0])
    }

    /** Resolves the tree, and asks for any source the tree now needs. */
    private class Binding(val entry: Preferences.Entry, var value: String, var retry: Json?, val status: (String, String) -> Unit)
    private val bindings = mutableMapOf<String, Binding>()
    private val defaults = mutableMapOf<String, String>()

    internal fun detachPreferences() {
        for (binding in bindings.values) {
            if (binding.entry.report === binding.status) binding.entry.report = null
        }
        bindings.clear()
    }

    /** Restore synchronously before the first render, then observe bound edits. */
    private fun preferences(s: Screen, resolved: Resolved): Boolean {
        val model = app ?: return false
        if (model.view.value.stack.lastOrNull() !== this) return false
        val seen = mutableSetOf<String>()
        var changed = false
        fun visit(nodes: List<ResolvedNode>) {
            for (w in nodes.filterIsInstance<ResolvedNode.Widget>()) {
                if (w.widget != "Preference") {
                    if (w.children !is IndexedRows) visit(w.children)
                    continue
                }
                val entry = model.saves.bind(w) ?: continue
                val id = w.id
                seen.add(id)
                val value = w.attr("value") ?: w.attrs["value"]?.bool?.toString().orEmpty()
                val retry = w.attrs["retry"]
                val binding = bindings[id]
                if (binding?.entry !== entry) {
                    if (binding != null) {
                        if (binding.entry.report === binding.status) binding.entry.report = null
                        if (binding.entry.profile != entry.profile) binding.entry.stop() else binding.entry.flush()
                    }
                    val fallback = defaults.getOrPut(id) {
                        val name = resolved.handler("$id input")?.handler?.get("set")?.string
                        val initial = name?.let { s.document["state"]?.get(it) }
                        initial?.let { Evaluate.eval(it, Scope(emptyMap(), params)).text } ?: value
                    }
                    val restore = entry.local ?: fallback
                    val next = Binding(entry, restore, retry) { event, text ->
                        if (model.view.value.stack.lastOrNull() === this && bindings[id]?.entry === entry) send(id, event, text)
                    }
                    bindings[id] = next
                    entry.report = next.status
                    if (restore != value) {
                        val bound = resolved.handler("$id input") ?: continue
                        val slot = Scope(s.state, params, bound.bindings).slot(bound.handler["set"]?.string ?: continue)
                        when (s.state[slot]) {
                            is Val.Bool -> s.set(slot, Val.Bool(restore.toBooleanStrictOrNull() ?: continue))
                            is Val.Num -> s.set(slot, Val.Num(restore.toDoubleOrNull()?.takeIf { it.isFinite() } ?: continue))
                            else -> if (!s.dispatch(resolved, id, "input", restore)) continue
                        }
                        changed = true
                    }
                    entry.retry()
                } else {
                    if (value != binding.value) {
                        binding.value = value
                        entry.edit(value)
                    }
                    if (binding.retry != retry) {
                        binding.retry = retry
                        entry.retry(manual = true)
                    }
                }
            }
        }
        visit(resolved.tree)
        for (id in bindings.keys - seen) {
            val binding = bindings.remove(id) ?: continue
            if (binding.entry.report === binding.status) binding.entry.report = null
            if (binding.entry.profile.isEmpty()) binding.entry.flush() else binding.entry.stop()
        }
        return changed
    }

    private var windowWidth = 0
    fun message(key: String, fallback: String, locale: java.util.Locale = java.util.Locale.getDefault()): String {
        val name = document?.get("storage")?.get("messages")?.string ?: return fallback
        val values = screen?.state?.get(name) ?: return fallback
        for (language in listOf(locale.toLanguageTag(), locale.language, "default")) {
            val text = values.get(language).get(key)
            if (text is Val.Str) return text.value
        }
        return fallback
    }

    fun compact(width: Int): Boolean = width < (screen?.mediumWidth ?: 600)

    fun resize(width: Int) {
        if (width <= 0 || width == windowWidth) return
        windowWidth = width
        rebuild()
    }

    private fun rebuild(changed: Set<String> = emptySet()) {
        val s = screen
        if (s == null) {
            state.value = state.value.copy(resolved = Resolved.EMPTY)
            return
        }
        val storage = document?.get("storage")
        if (storage != null && !paused && app != null && app.view.value.stack.lastOrNull() === this) {
            for (spec in storage["collections"]?.array ?: listOfNotNull(storage["collection"])) {
                val name = spec["name"]?.string ?: continue
                val path = spec["path"]?.string.orEmpty()
                val home = app.collectionHome
                val key = digest(client.server,client.linkHost.orEmpty(),client.profile.orEmpty(),
                    if (path.isEmpty()) "local" else client.tokens.token.orEmpty(),path,spec["id"]?.string ?: name)
                if (collections[name] == null && !app.pollingSuspended && (path.isEmpty() || !client.tokens.token.isNullOrEmpty()) && home != null) {
                    val local = app.collections.getOrPut(key) { LocalCollection(spec,client,home,scope) }
                    collections[name] = local
                    connect(local)
                }
                val local = collections[name]
                if (local != null) { if (changed.isEmpty() || spec["query"]?.string!=null) local.apply(s,spec) } else {
                    s.set(name, Val.Arr(emptyList()))
                    s.set(spec["status"]?.string.orEmpty(), Val.Obj(mapOf("locked" to Val.Bool(true))))
                }
            }
            for (key in storage["shared"]?.array.orEmpty().mapNotNull { it.string }) {
                val id = digest(client.server,client.linkHost.orEmpty(),client.tokens.token.orEmpty(),client.profile.orEmpty(),key)
                val old = app.shared[id]
                if (!sharedLoaded && old != null) s.set(key,old)
                else s.state[key]?.let { app.shared[id] = it }
            }
            sharedLoaded = true
        }
        val previous = state.value.resolved
        val spec = storage?.get("collection")
        val invalidated = if(changed.isNotEmpty() && spec?.get("query")?.string!=null) changed+spec["name"]?.string.orEmpty() else changed
        var next = s.resolve(entries, windowWidth, previous, invalidated)
        // A server source's answer belongs to the arguments its
        // `<DataSource>` has when it is first reached. One source can sit
        // inside another, so this repeats until nothing new is reached.
        while (true) {
            val reached = next.sources.filter { arrived.containsKey(it.name) && !has(it) }
            if (reached.isEmpty()) break
            for (request in reached) {
                val value = arrived[request.name] ?: continue
                keep(DataEntry(request.instance, request.args, Loaded.Value(Val.of(value))))
            }
            reached.forEach { arrived.remove(it.name) }
            next = s.resolve(entries, windowWidth)
        }
        var updated = hasInitialFields && s.initialise(next)
        for (request in next.sources) {
            val name = request.status ?: continue
            val loaded = entries.firstOrNull { it.source == request.instance && it.args == request.args }?.loaded
            val status = when {
                key(request) in refreshing -> if (loaded == null) "loading" else "stale"
                loaded is Loaded.Value -> "fresh"
                loaded is Loaded.Failed -> "failed"
                else -> "loading"
            }
            if (s.state[name]?.text != status) {
                s.set(name, Val.Str(status))
                updated = true
            }
        }
        if (updated) next = s.resolve(entries, windowWidth)
        if (preferences(s, next)) next = s.resolve(entries, windowWidth)
        val live = next.sources.map { it.instance }.toSet()
        entries.removeAll { ('@' in it.source || '[' in it.source) && it.source !in live }
        state.value = state.value.copy(resolved = next, pageError = null)
        if (phase != Phase.Ready || paused) return
        updateServices()
        schedule(next.sources)
        cancelExcept(next.sources.map(::key).toSet())
        for (request in next.sources) {
            if (!has(request) && key(request) !in inFlight) fetch(request, share = true)
        }
    }

    private fun detach(k: String) {
        readers.remove(k)
        val job = inFlight.remove(k) ?: return
        if (job !in inFlight.values) job.cancel()
    }

    private fun cancelExcept(live: Set<String>) {
        for (k in inFlight.keys - live) {
            detach(k)
            refreshing.remove(k)
        }
    }

    private val paged = mutableSetOf<String>()

    internal fun uncover() {
        updateServices()
        val sources = state.value.resolved.sources
        if (sources.none { key(it) in paged }) return reload(false)
        resumeScreen()
        sources.filter { key(it) !in paged }.forEach { refresh(it.instance) }
    }

    fun more(name: String) {
        val request = state.value.resolved.sources.singleOrNull { it.instance == name } ?: return
        if (key(request) in inFlight) return
        val entry = entries.firstOrNull { it.source == name && it.args == request.args } ?: return
        val previous = (entry.loaded as? Loaded.Value)?.value ?: return
        val cursor = (previous.get("next") as? Val.Str)?.value?.takeIf { it.isNotEmpty() } ?: return
        paged.add(key(request))
        val args = request.args + Arg("cursor", cursor)
        fetch(request, request.copy(args = args), previous)
    }

    private fun fetch(request: SourceRequest, continuation: SourceRequest? = null, previous: Val? = null, share: Boolean = false) {
        val k = key(request)
        val mine = generation
        if (share) {
            val peer = readers.entries.firstOrNull {
                it.value.share && it.value.request.name == request.name && it.value.request.args == request.args
            }
            if (peer != null) {
                readers[k] = Reader(peer.value.ticket, request, true)
                inFlight[k] = inFlight.getValue(peer.key)
                return
            }
        }
        val ticket = Any()
        readers[k] = Reader(ticket, request, share)
        val job = scope.launch(start = CoroutineStart.LAZY) {
            if (share && request.debounce > 0) kotlinx.coroutines.delay(request.debounce)
            val answer = client.data(path, query, continuation ?: request)
            if (!isActive || mine != generation) return@launch
            val recipients = readers.filterValues { it.ticket === ticket }
            for ((key, reader) in recipients) {
                inFlight.remove(key)
                readers.remove(key)
                if (refreshing.remove(key)) entries.removeAll { it.source == reader.request.instance && it.args == reader.request.args }
            }
            fun deliver(loaded: Loaded) {
                for (reader in recipients.values) keep(DataEntry(reader.request.instance, reader.request.args, loaded))
            }
            if (previous != null) {
                if (answer is Answer.Failed && app?.handle(answer.failure, this@ScreenSession) == true) return@launch
                val value = (answer as? Answer.Ok)?.value?.get(request.name)
                val merged = value?.let { mergePage(previous, Val.of(it)) }
                if (merged == null) {
                    state.value = state.value.copy(pageError = request.instance)
                    return@launch
                }
                entries.removeAll { it.source == request.instance && it.args == request.args }
                keep(DataEntry(request.instance, request.args, Loaded.Value(merged)))
                rebuild()
                return@launch
            }
            when (answer) {
                is Answer.Ok -> {
                    val value = answer.value[request.name]
                    val loaded = if (value != null) Loaded.Value(Val.of(value)) else Loaded.Failed("The server sent no data for this part of the screen.")
                    deliver(loaded)
                }
                is Answer.Failed -> {
                    if (answer.failure === Failure.NotFound) {
                        showNotFound()
                        return@launch
                    }
                    if (app != null && app.handle(answer.failure, this@ScreenSession)) return@launch
                    deliver(Loaded.Failed(answer.failure.text))
                }
            }
            rebuild()
        }
        inFlight[k] = job
        job.start()
    }

    private companion object {
        /**
         * The most answers kept for one source. Going back to earlier
         * arguments, as when a search is shortened, shows at once.
         */
        const val KEPT_PER_SOURCE = 8
    }
}

internal fun mergePage(previous: Val, page: Val): Val? {
    val rows = (previous.get("items") as? Val.Arr)?.items ?: return null
    val more = (page.get("items") as? Val.Arr)?.items ?: return null
    val cursor = (page.get("next") as? Val.Str)?.value ?: return null
    val fields = (page as? Val.Obj)?.fields?.toMutableMap() ?: return null
    val ids = mutableSetOf<String>()
    fields["items"] = Val.Arr((rows + more).filter { row ->
        val id = (row.get("id") as? Val.Str)?.value ?: return null
        if (id.isEmpty()) return null
        ids.add(id)
    })
    if (cursor == previous.get("next").text) fields["next"] = Val.Str("")
    return Val.Obj(fields)
}
