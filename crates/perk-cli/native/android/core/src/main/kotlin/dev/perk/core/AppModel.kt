package dev.perk.core

import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

/**
 * The running app: the navigation stack, and what a link or an action does
 * to it. The composables in `dev.perk.ui` draw this and call back into it.
 *
 * Every method is called on the main thread.
 */
class AppModel(
    val config: AppConfig,
    manifest: Manifest,
    tokens: TokenStore,
    transport: Transport = UrlTransport(),
    /** The main thread. A test passes its own. */
    main: CoroutineContext = Dispatchers.Main.immediate,
    io: CoroutineContext = Dispatchers.IO,
    private val preferences: PreferenceStore = MemoryPreferences(),
    installationDirectory: java.io.File? = null,
) {
    /** What the app shows now. */
    data class View(
        /**
         * The screens on the navigation stack. The first is the root, and
         * the last is the one in front.
         */
        val stack: List<ScreenSession>,
        /** A message for a dialog, such as why an action failed. */
        val alert: String? = null,
        /** Set when the server refuses this build. The app then shows only this. */
        val updateRequired: String? = null,
        val tab: Int = 0,
        val confirmingLeave: Boolean = false,
    )

    var manifest: Manifest = manifest
        private set

    val client = Client(config.server, config.version, tokens, transport, io, installationDirectory?.let(config::installation))
    private val scope = CoroutineScope(SupervisorJob() + main)

    private val hostKey = "perk.linkHost." + client.server

    init {
        val hosts = config.navigation.linkHosts
        if (hosts.size > 1) client.linkHost = preferences.read(hostKey)?.value?.takeIf { it in hosts }
    }

    internal val downloads = installationDirectory?.let { Downloads(java.io.File(it, "perk-downloads"), client) }
    internal val collectionHome = installationDirectory?.resolve("perk-collections")
    internal val collections = mutableMapOf<String,LocalCollection>()
    internal val shared = mutableMapOf<String, Val>()
    internal val saves = Preferences(client, preferences, scope)

    fun flushPreferences() = saves.flush()

    /** Opens a URL outside the app. The activity sets this. */
    var resetDeviceSessions: () -> Unit = {}
    private fun resetServices() {
        profileServices.reset()
        stack.forEach { it.closeServices() }
        resetDeviceSessions()
        collections.values.forEach { it.lock() }
        collections.clear()
        transferChanged()
    }
    fun openReminder(path:String) {
        val current = stack.lastOrNull() ?: return
        if (path.startsWith("/") && !path.startsWith("//") && Routes.target(manifest.routes,current.path,path) is Target.Screen)
            open(path,current)
    }
    var deviceAction: suspend (String, List<Json>) -> Json = { _, _ -> outcome("unavailable") }
    var serviceForeground = true
        set(value) {
            if (field == value) return
            field = value
            stack.lastOrNull()?.updateServices()
        }
    val applicationServices = ServiceStore()
    val profileServices = ServiceStore()
    var makeService: ((AppModel, ScreenSession, String) -> ServiceBinding?)? = null
    var platformHost: java.lang.ref.WeakReference<Any>? = null
    val sessionActions = mutableMapOf<String, suspend (ScreenSession, Json) -> Json>()
    val nativeActions = mutableMapOf<String, suspend (Json) -> Json>()
    var openUrl: (String) -> Unit = {}

    var openBrowser: (String) -> Unit = { openUrl(it) }
    var requestNotifications: () -> Unit = {}
    var onIdentityChanged: () -> Unit = {}
    private val navigation = config.navigation
    private val parked = mutableMapOf<Int, List<ScreenSession>>()
    private var browserLogin: BrowserLogin? = null
    private var intended: Pair<String, String>? = null
    private var identity = client.tokens.token
    private val state = MutableStateFlow(View(emptyList()))
    val view: StateFlow<View> get() = state

    private var pendingLeave: (() -> Unit)? = null

    internal fun askBeforeLeaving(proceed: () -> Unit) {
        if (pendingLeave != null) return
        pendingLeave = proceed
        state.value = state.value.copy(confirmingLeave = true)
    }

    fun answerLeave(allow: Boolean) {
        val proceed = pendingLeave
        pendingLeave = null
        state.value = state.value.copy(confirmingLeave = false)
        if (allow) proceed?.invoke()
    }

    private var stack: List<ScreenSession>
        get() = state.value.stack
        set(value) {
            if (stack.lastOrNull() !== value.lastOrNull()) {
                browserLogin = null
                stack.lastOrNull()?.deactivate()
                saves.flush()
            }
            state.value = state.value.copy(stack = value)
        }

    init {
        val root = session(navigation.tabs.firstOrNull()?.path ?: "/")
        stack = listOf(root)
        root.start()
    }

    /** Keep covered screens alive independently for each native tab. */
    fun retainedIds() = (stack + parked.values.flatten()).map { it.id }

    fun selectTab(index: Int) {
        if (index !in navigation.tabs.indices || index == state.value.tab) return
        val source = stack.last()
        source.beforeLeaving(discarding = false) {
            if (stack.lastOrNull() !== source) return@beforeLeaving
            parked[state.value.tab] = stack
            val previous = parked.remove(index)
            browserLogin = null
            stack = previous ?: listOf(session(navigation.tabs[index].path))
            state.value = state.value.copy(tab = index)
            if (previous == null || stack.last().view.value.phase == ScreenSession.Phase.Loading) stack.last().start()
            else stack.last().resumeScreen()
        }
    }

    private fun href(s: ScreenSession) = if (s.query.isEmpty()) s.path else s.path + "?" + Routes.formEncode(s.query)

    /** Never reuse a mounted private view after a session transition. */
    private fun reconcileAccount(): Boolean {
        saves.reconcileIdentity()
        if (identity == client.tokens.token) return false
        resetServices()
        val revoke = identity != null
        identity?.let { downloads?.revoke(it) }
        identity = client.tokens.token
        parked.clear()
        if (revoke) {
            intended = null
            stack.lastOrNull()?.clearPrivateState()
        }
        browserLogin = null
        onIdentityChanged()
        if (stack.size > 1) stack = stack.dropLast(1).map { session(href(it)) } + stack.last()
        return true
    }

    /** Reconcile credentials even after navigation, but never redirect a different screen. */
    private fun acceptReply(from: ScreenSession): Boolean {
        val changed = reconcileAccount()
        if (stack.lastOrNull() === from) return true
        if (changed) reloadCurrent()
        return false
    }

    internal fun lockDevice() {
        client.tokens.token = null
        client.profile = null
        collections.values.forEach { it.lock() }
        collections.clear()
        transferChanged()
        shared.clear()
        (stack + parked.values.flatten()).forEach { it.clearPrivateState() }
        reconcileAccount()
        parked.clear()
        intended = null
        browserLogin = null
        val root = session(navigation.tabs.firstOrNull()?.path ?: "/")
        state.value = state.value.copy(stack = listOf(root), tab = 0, alert = null)
        root.start()
    }

    fun selectProfile(id: String?, from: ScreenSession) {
        if (stack.lastOrNull() !== from || client.profile == id) return
        if (id != null && !id.matches(Regex("[a-zA-Z0-9._-]{1,128}"))) return
        resetServices()
        client.profile = id
        (stack + parked.values.flatten()).forEach { it.clearPrivateState() }
        parked.clear()
        saves.reconcileIdentity()
        intended = null
        browserLogin = null
        val root = session(navigation.tabs.firstOrNull()?.path ?: "/")
        state.value = state.value.copy(stack = listOf(root), tab = 0, alert = null)
        root.start()
    }

    fun deliver(url: String, notification: Boolean = false): Boolean =
        follow(url, notification, visit = false)

    private fun follow(url: String, notification: Boolean, visit: Boolean): Boolean {
        if (state.value.updateRequired != null) return false
        val source = stack.last()
        when (navigation.classify(url)) {
            "callback" -> {
                if (notification || visit) return false
                val login = browserLogin ?: return false
                if (login.source !== source || source.posting) return false
                val fields = login.finish(url) ?: return false
                val finish = navigation.authFinish ?: return false
                browserLogin = null
                submit(finish, fields, source)
            }
            "link" -> {
                val uri = java.net.URI(url)
                if (uri.path == navigation.authStart || uri.path == navigation.authFinish) return false
                val path = url.removePrefix("https://${uri.host}").substringBefore('#')
                when (val target = Routes.target(manifest.routes, source.path, path)) {
                    is Target.Screen -> {
                        val fragment = uri.fragment
                        val destination = if (!fragment.isNullOrEmpty() && target.query.none { it.name == "fragment" }) {
                            val separator = if ('?' in path) "&" else "?"
                            path + separator + Routes.formEncode(listOf(Field("fragment", fragment)))
                        } else path
                        if (visit || (navigation.linkHosts.size > 1 && uri.host != client.linkHost)) {
                            switchHost(uri.host, source, destination, remember = !visit)
                        } else open(destination, source)
                    }
                    is Target.Web -> if (visit) return false else openBrowser(url)
                    else -> return false
                }
            }
            else -> return false
        }
        return true
    }

    private fun switchHost(host: String, source: ScreenSession, destination: String? = null, remember: Boolean = true) {
        if (navigation.linkHosts.size < 2 || host !in navigation.linkHosts) return
        source.beforeLeaving {
            if (stack.lastOrNull() !== source) return@beforeLeaving
            saves.flush()
            val previous = stack + parked.values.flatten()
            if (saves.hasPendingOnce || previous.any { it.posting }) {
                state.value = state.value.copy(alert = "A save is in progress. Try switching sites again shortly.")
                return@beforeLeaving
            }
            previous.forEach { it.clearPrivateState() }
            parked.clear()
            browserLogin = null
            intended = null
            resetServices()
            client.linkHost = host
            if (remember) preferences.write(hostKey, PreferenceValue(host, null, null))
            saves.reconcileIdentity()
            val root = navigation.tabs.firstOrNull()?.path ?: "/"
            val next = listOf(session(root)) + listOfNotNull(destination?.takeIf { it != root }?.let { session(it) })
            state.value = state.value.copy(stack = next, tab = 0, alert = null)
            next.last().start()
        }
    }

    private fun reloadCurrent() {
        val current = stack.lastOrNull() ?: return
        if (current.view.value.phase == ScreenSession.Phase.Loading) current.start()
        else current.reload(resetState = false)
    }

    /** Stops every request the app is waiting for. */
    fun close() {
        stack.forEach { it.closeServices() }
        profileServices.reset()
        applicationServices.reset()
        scope.cancel()
    }

    fun dismissAlert() {
        state.value = state.value.copy(alert = null)
    }

    /** A new screen for a path in the app, or the not-found screen. */
    private fun session(href: String): ScreenSession {
        val target = Routes.target(manifest.routes, "/", href)
        if (target is Target.Screen) return session(target)
        return ScreenSession(null, href, emptyMap(), emptyList(), client, this, scope)
    }

    private fun session(target: Target.Screen): ScreenSession =
        ScreenSession(manifest.documents[target.route], target.path, target.params.associate { it.name to it.value }, target.query, client, this, scope)

    /**
     * Follows an `href` pressed on [session]. A path with a screen is
     * pushed. Anything else goes to the browser.
     */
    fun open(href: String, from: ScreenSession) {
        if (stack.lastOrNull() !== from) return
        if (href.startsWith("perk:visit/")) {
            val raw = "https://" + href.removePrefix("perk:visit/")
            follow(raw, notification = false, visit = true)
            return
        }
        if (href.startsWith("perk:host/")) {
            switchHost(href.removePrefix("perk:host/"), from)
            return
        }
        if (href == "perk:notifications") {
            if (navigation.pushAction != null) requestNotifications()
            return
        }
        if (href == navigation.authStart && navigation.authFinish != null && navigation.authCallback != null) {
            if (!client.server.startsWith("https://")) return
            val login = BrowserLogin(from)
            browserLogin = login
            openBrowser(login.url(client.url(href)))
            return
        }
        when (val target = Routes.target(manifest.routes, from.path, href)) {
            is Target.Screen -> {
                val at = stack.indexOf(from)
                if (at < 0) return
                from.beforeLeaving(discarding = false) {
                    if (stack.lastOrNull() !== from) return@beforeLeaving
                    val next = session(target)
                    stack = stack.take(at + 1) + next
                    next.start()
                }
            }
            is Target.Web -> openUrl(client.url(target.url))
            is Target.External -> openUrl(target.url)
            Target.None -> {}
        }
    }

    /** The user went back, and [count] screens are left. */
    fun pop(count: Int) {
        if (count < 1 || count >= stack.size) return
        val leaving = stack.last()
        leaving.beforeLeaving {
            if (stack.lastOrNull() !== leaving) return@beforeLeaving
            stack = stack.take(count)
            // What the screen now in front shows may have changed while it was covered.
            if (stack.last().view.value.phase == ScreenSession.Phase.Loading) stack.last().start()
            else stack.last().uncover()
        }
    }

    /** The app came back to the foreground. */
    internal var pollingSuspended = false
        private set
    var transferService: (Boolean) -> Unit = {}
    private var transferring = false
    internal fun transferChanged() {
        val active = collections.values.any { it.hasTransfer }
        if (!active && pollingSuspended) collections.values.forEach { it.stop() }
        if (active != transferring) {
            transferring = active
            transferService(active)
        }
    }
    fun suspendPolling() {
        pollingSuspended = true
        collections.values.filterNot {it.hasTransfer}.forEach { it.stop() }
        stack.lastOrNull()?.suspendScreen()
    }

    fun resumeIfSuspended() { if (pollingSuspended) resume() }

    fun resume() {
        pollingSuspended = false
        reconcileAccount()
        saves.flush()
        if (stack.last().view.value.phase == ScreenSession.Phase.Ready) stack.last().uncover() else reloadCurrent()
        collections.values.forEach { stack.lastOrNull()?.connect(it) }
    }

    /**
     * Posts a `<Button action>` without waiting for it. The post goes on if
     * the button leaves the screen while the server answers.
     */
    fun submit(action: String, fields: List<Arg>, from: ScreenSession, reset: String? = null) {
        scope.launch { post(action, fields, from, reset) }
    }

    /**
     * Posts a `<Button action>` pressed on [from], and follows the redirect
     * the action answers with.
     */
    suspend fun post(action: String, fields: List<Arg>, from: ScreenSession, reset: String? = null) {
        val clear = from.resetAfterSave(reset)
        if (from.posting || stack.lastOrNull() !== from) return
        from.posting = true
        val answer = try {
            client.post(action, fields.mapNotNull { arg -> arg.text?.let { Field(arg.name, it) } })
        } finally {
            from.posting = false
        }
        if (!acceptReply(from)) return
        when (answer) {
            is Answer.Ok -> {
                clear()
                val destination = intended?.takeIf { it.first == from.id && client.tokens.token != null }?.second
                if (destination != null) intended = null
                val redirect = answer.value.redirect ?: destination
                val target = Routes.target(manifest.routes, from.path, redirect ?: "")
                // Signing out clears private state and puts the old session in
                // Loading. follow() starts a fresh session in that case, even
                // for a same-route redirect. A quiet reload would do nothing.
                if (target is Target.Screen && (target.path != from.path || target.query != from.query))
                    from.beforeLeaving { follow(redirect, from) }
                else follow(redirect, from)
            }
            is Answer.Failed -> if (!handle(answer.failure, from)) state.value = state.value.copy(alert = answer.failure.text)
        }
    }

    internal fun upload(w: ResolvedNode.Widget, file: SelectedFile, from: ScreenSession, done: (Boolean) -> Unit): kotlinx.coroutines.Job? {
        val action = w.attr("action")
        val name = w.attr("name")
        if (action == null || name == null || from.posting || stack.lastOrNull() !== from) { done(false); return null }
        val fields = w.fields.orEmpty().mapNotNull { arg -> arg.text?.let { Field(arg.name, it) } }
        from.posting = true
        return scope.launch {
            val answer = try {
                client.upload(action, fields, name, file)
            } finally {
                from.posting = false
            }
            if (!acceptReply(from)) return@launch
            done(answer is Answer.Ok)
            when (answer) {
                is Answer.Ok -> answer.value.redirect?.let { redirect ->
                    val target=Routes.target(manifest.routes,from.path,redirect)
                    if (target is Target.Screen && (target.path != from.path || target.query != from.query))
                        from.beforeLeaving { follow(redirect,from) }
                    else follow(redirect,from)
                }
                is Answer.Failed -> if (!handle(answer.failure, from)) state.value = state.value.copy(alert = answer.failure.text)
            }
        }
    }

    /**
     * Goes where an action's redirect says.
     *
     * A redirect to a screen already on the stack goes back to it. Any
     * other screen takes the place of the one that posted, so signing in
     * does not leave the login screen behind the account. Either way the
     * screen starts again from its initial `$state` with fresh data, as a
     * page does in a browser.
     */
    private fun follow(redirect: String?, from: ScreenSession) {
        if (stack.lastOrNull() !== from) return
        val at = stack.lastIndex
        when (val target = Routes.target(manifest.routes, from.path, redirect ?: "")) {
            is Target.Screen -> {
                val existing = (at downTo 0).firstOrNull { stack[it].path == target.path && stack[it].query == target.query }
                if (existing != null && stack[existing].view.value.phase == ScreenSession.Phase.Ready) {
                    stack = stack.take(existing + 1)
                    stack[existing].reload(resetState = false)
                } else {
                    val next = session(target)
                    stack = stack.take(at) + next
                    next.start()
                }
            }
            is Target.Web -> {
                openUrl(client.url(target.url))
                from.reload(resetState = false)
            }
            is Target.External -> {
                openUrl(target.url)
                from.reload(resetState = false)
            }
            Target.None -> if (from.view.value.phase == ScreenSession.Phase.Loading) from.start() else from.reload(resetState = false)
        }
    }

    /**
     * Deals with a failure that belongs to the whole app. Returns false for
     * one the screen should show itself.
     */
    internal fun handle(failure: Failure, from: ScreenSession): Boolean = when (failure) {
        is Failure.UpdateRequired -> {
            state.value = state.value.copy(updateRequired = failure.message)
            true
        }
        Failure.Unauthorized -> {
            reconcileAccount()
            // The login screen takes the place of the screen that needed a
            // user, so going back does not land on it again.
            val at = stack.indexOf(from)
            val target = Routes.target(manifest.routes, from.path, config.loginPath)
            if (at != stack.lastIndex) {
                if (stack.lastOrNull()?.view?.value?.phase == ScreenSession.Phase.Loading) reloadCurrent()
                true
            } else if (target !is Target.Screen || target.path == from.path) {
                from.unauthorized()
                true
            } else {
                val login = session(target)
                intended = login.id to href(from)
                stack = stack.take(at) + login
                login.start()
                true
            }
        }
        Failure.NotFound, is Failure.Message -> false
    }

    /**
     * Replaces the app's screens with a newer build's, under `perk dev`.
     * Every screen on the stack opens again at the same path.
     */
    fun install(manifest: Manifest) {
        val unchanged = manifest.sameAs(this.manifest)
        this.manifest = manifest
        if (unchanged) {
            // Only the server changed. The screens keep their state.
            reloadCurrent()
            return
        }
        parked.clear()
        stack = stack.map { old -> session(href(old)) }
        for (s in stack) s.start()
    }
}
