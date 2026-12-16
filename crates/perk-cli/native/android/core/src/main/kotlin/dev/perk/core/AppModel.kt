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
    preferences: PreferenceStore = MemoryPreferences(),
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
    )

    var manifest: Manifest = manifest
        private set

    val client = Client(config.server, config.version, tokens, transport, io)
    private val scope = CoroutineScope(SupervisorJob() + main)

    internal val saves = Preferences(client, preferences, scope)

    fun flushPreferences() = saves.flush()

    /** Opens a URL outside the app. The activity sets this. */
    var openUrl: (String) -> Unit = {}

    private val state = MutableStateFlow(View(emptyList()))
    val view: StateFlow<View> get() = state

    private var stack: List<ScreenSession>
        get() = state.value.stack
        set(value) {
            if (stack.lastOrNull() !== value.lastOrNull()) {
                stack.lastOrNull()?.detachPreferences()
                saves.flush()
            }
            state.value = state.value.copy(stack = value)
        }

    init {
        val root = session("/")
        stack = listOf(root)
        root.start()
    }

    /** Stops every request the app is waiting for. */
    fun close() {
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
        when (val target = Routes.target(manifest.routes, from.path, href)) {
            is Target.Screen -> {
                val at = stack.indexOf(from)
                if (at < 0) return
                from.beforeLeaving {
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
            stack.last().reload(resetState = false)
        }
    }

    /** The app came back to the foreground. */
    fun resume() {
        saves.flush()
        stack.lastOrNull()?.reload(resetState = false)
    }

    /**
     * Posts a `<Button action>` without waiting for it. The post goes on if
     * the button leaves the screen while the server answers.
     */
    fun submit(action: String, fields: List<Arg>, from: ScreenSession) {
        scope.launch { post(action, fields, from) }
    }

    /**
     * Posts a `<Button action>` pressed on [from], and follows the redirect
     * the action answers with.
     */
    suspend fun post(action: String, fields: List<Arg>, from: ScreenSession) {
        if (from.posting) return
        from.posting = true
        val answer = client.post(action, fields.mapNotNull { arg -> arg.text?.let { Field(arg.name, it) } })
        from.posting = false
        saves.reconcileIdentity()
        when (answer) {
            is Answer.Ok -> follow(answer.value.redirect, from)
            is Answer.Failed -> if (!handle(answer.failure, from)) state.value = state.value.copy(alert = answer.failure.text)
        }
    }

    internal fun upload(w: ResolvedNode.Widget, file: SelectedFile, from: ScreenSession, done: (Boolean) -> Unit) {
        val action = w.attr("action")
        val name = w.attr("name")
        if (action == null || name == null || from.posting || stack.lastOrNull() !== from) return done(false)
        val fields = w.fields.orEmpty().mapNotNull { arg -> arg.text?.let { Field(arg.name, it) } }
        from.posting = true
        scope.launch {
            val answer = try {
                client.upload(action, fields, name, file)
            } finally {
                from.posting = false
            }
            saves.reconcileIdentity()
            if (stack.lastOrNull() !== from) return@launch
            done(answer is Answer.Ok)
            when (answer) {
                is Answer.Ok -> answer.value.redirect?.let { redirect -> from.beforeLeaving { follow(redirect, from) } }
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
        val at = stack.indexOf(from)
        if (at < 0) {
            stack.lastOrNull()?.reload(resetState = false)
            return
        }
        when (val target = Routes.target(manifest.routes, from.path, redirect ?: "")) {
            is Target.Screen -> {
                val existing = (at downTo 0).firstOrNull { stack[it].path == target.path && stack[it].query == target.query }
                if (existing != null && stack[existing].view.value.phase == ScreenSession.Phase.Ready) {
                    stack = stack.take(existing + 1)
                    stack[existing].reload(resetState = true)
                } else {
                    val next = session(target)
                    stack = stack.take(at) + next
                    next.start()
                }
            }
            is Target.Web -> {
                openUrl(client.url(target.url))
                from.reload(resetState = true)
            }
            is Target.External -> {
                openUrl(target.url)
                from.reload(resetState = true)
            }
            Target.None -> from.reload(resetState = true)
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
            saves.reconcileIdentity()
            // The login screen takes the place of the screen that needed a
            // user, so going back does not land on it again.
            val at = stack.indexOf(from)
            val target = Routes.target(manifest.routes, from.path, config.loginPath)
            if (at < 0 || target !is Target.Screen || target.path == from.path) {
                false
            } else {
                val login = session(target)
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
            stack.lastOrNull()?.reload(resetState = false)
            return
        }
        stack = stack.map { old -> session(if (old.query.isEmpty()) old.path else old.path + "?" + Routes.formEncode(old.query)) }
        for (s in stack) s.start()
    }
}
