package dev.perk.ui

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.net.Uri
import android.view.ViewGroup.LayoutParams
import android.webkit.CookieManager
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebMessage
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.webkit.ProfileStore
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import dev.perk.core.*
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** State belongs to the mounted document. Attribute updates only deliver changed values. */
@Composable
internal fun WebWidget(w: ResolvedNode.Widget) {
    val app = LocalApp.current
    val session = LocalSession.current
    val policy = remember(w.attrs) { runCatching { WebPolicy.of(w) }.getOrNull() }
    Box(Modifier.styled(Style(w), growsByDefault = true).boundedHeight(), contentAlignment = Alignment.Center) {
        if (policy == null) {
            Notice("Cannot open document", "Invalid content policy.")
            return@Box
        }
        var retry by remember(policy) { mutableIntStateOf(0) }
        key(policy, retry) {
            val scope = rememberCoroutineScope()
            val page = remember { Document(policy, session, app, w, scope) }
            val lifecycle = LocalLifecycleOwner.current.lifecycle
            val activity = LocalActivity.current
            DisposableEffect(page) {
                val observer = LifecycleEventObserver { _, event ->
                    when (event) {
                        Lifecycle.Event.ON_STOP -> page.suspendView()
                        Lifecycle.Event.ON_START -> page.resumeView()
                        else -> {}
                    }
                }
                lifecycle.addObserver(observer)
                val guard: (() -> Unit) -> Unit = { page.requestLeave(it) }
                if (policy.confirm) session.confirmLeave = guard
                onDispose {
                    lifecycle.removeObserver(observer)
                    if (session.confirmLeave === guard) session.confirmLeave = null
                    page.invalidate()
                }
            }
            BackHandler(enabled = app.view.value.stack.lastOrNull() === session) {
                val depth = app.view.value.stack.size
                if (depth > 1) app.pop(depth - 1)
                else session.beforeLeaving { activity?.finish() }
            }
            LaunchedEffect(page.loading) {
                if (page.loading) {
                    delay(30000)
                    if (page.loading) page.fail("The page did not finish loading.")
                }
            }
            LaunchedEffect(page.waiting) {
                if (page.waiting) {
                    delay(10000)
                    if (page.waiting) page.fail("The page did not confirm the bridge version.")
                }
            }
            LaunchedEffect(page.leaveId) {
                if (page.leaveId != null) {
                    delay(10000)
                    page.timeout()
                }
            }
            if (page.offerChoice) {
                AlertDialog(
                    onDismissRequest = { page.stay() },
                    title = { Text("Changes may be unsaved") },
                    text = { Text("The page did not confirm it is safe to leave.") },
                    confirmButton = { TextButton(onClick = { page.retryLeave() }) { Text("Retry") } },
                    dismissButton = {
                        TextButton(onClick = { page.stay() }) { Text("Stay") }
                        TextButton(onClick = { page.discard() }) { Text("Discard") }
                    },
                )
            }
            val error = page.error
            if (error != null) {
                Notice("Cannot open document", error, "Retry") {
                    session.send(w.id, "status", "retry")
                    if (policy.launch == null) retry++
                    else session.reload(resetState = false) // Only a fresh grant can reopen this document.
                }
            } else {
                AndroidView(
                    factory = { page.create(it) },
                    modifier = Modifier.fillMaxSize(),
                    onRelease = { page.release(it) },
                    update = { page.update(w) },
                )
                if (page.loading || page.waiting) CircularProgressIndicator()
            }
        }
    }
}

/** Only delete Perk's disposable profiles. WebKit can retain a loaded profile
 * until the process exits, so sweep orphans before the first mount as well. */
private object DocumentProfiles {
    private const val PREFIX = "perk-ephemeral-"
    private var swept = false

    private fun remove(store: ProfileStore, name: String) {
        try {
            store.deleteProfile(name)
        } catch (_: IllegalStateException) {
            // Loaded profiles may still be held by the renderer until process exit.
        }
    }

    fun attach(view: WebView): String {
        val store = ProfileStore.getInstance()
        if (!swept) {
            swept = true
            store.allProfileNames.filter { it.startsWith(PREFIX) }.forEach { name ->
                remove(store, name)
            }
        }
        val name = PREFIX + UUID.randomUUID()
        WebViewCompat.setProfile(view, name)
        return name
    }

    fun release(name: String) {
        val store = ProfileStore.getInstance()
        store.getProfile(name)?.let { profile ->
            profile.cookieManager.removeAllCookies(null)
            profile.webStorage.deleteAllData()
        }
        remove(store, name)
    }
}

private class Document(
    val policy: WebPolicy,
    val session: ScreenSession,
    val app: AppModel,
    private var widget: ResolvedNode.Widget,
    private val scope: CoroutineScope,
) : WebViewClient() {
    // A fresh origin per bundled document, with no network fallback or shared storage.
    private val url: String = policy.source?.let { source ->
        val uri = java.net.URI(source)
        buildString {
            append(WebPolicy.origin(source))
            append(uri.rawPath.ifEmpty { "/" })
            uri.rawQuery?.let { append('?').append(it) }
            uri.rawFragment?.let { append('#').append(it) }
        }
    } ?: "https://${UUID.randomUUID()}.invalid/${policy.asset}"
    private val origin: String = requireNotNull(WebPolicy.origin(url))
    private val bridge = WebBridge(policy.receive)
    private var browser: WebView? = null
    private var profile: String? = null
    private var exchange: Job? = null
    private var started = false
    private var registered = false
    private var paused = false
    private var dead = false
    private var proceed: (() -> Unit)? = null
    private val sent = mutableMapOf<String, Json?>()
    var loading by mutableStateOf(true)
    var waiting by mutableStateOf(false)
    var error by mutableStateOf<String?>(null)
    var leaveId by mutableStateOf<String?>(null)
    var offerChoice by mutableStateOf(false)

    private fun current() = app.view.value.stack.lastOrNull() === session && app.view.value.updateRequired == null

    private fun status(value: String) {
        if (current()) session.send(widget.id, "status", value)
    }

    @SuppressLint("SetJavaScriptEnabled")
    fun create(context: Context): WebView {
        val view = WebView(context)
        // AndroidView measures a bounded slot, but WebView also reads its own
        // layout params when resolving CSS viewport heights. Wrap-content can
        // collapse a full-height flex document to zero before it has content.
        view.layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT)
        browser = view
        if (WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE)) {
            profile = runCatching { DocumentProfiles.attach(view) }.getOrNull()
        }
        // Local shells use a unique non-network origin even on older devices.
        if (profile == null && policy.source != null) {
            fail("Update Android System WebView to isolate remote content.")
            return view
        }
        view.webViewClient = this
        with(view.settings) {
            allowContentAccess = false
            allowFileAccess = false
            javaScriptCanOpenWindowsAutomatically = false
            setSupportMultipleWindows(true) // With no chrome delegate, requests for new windows fail.
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            cacheMode = WebSettings.LOAD_NO_CACHE
            blockNetworkLoads = policy.asset != null
            javaScriptEnabled = policy.scripts
        }
        val cookies = if (profile != null) WebViewCompat.getProfile(view).cookieManager else CookieManager.getInstance()
        cookies.setAcceptThirdPartyCookies(view, false)
        if (policy.bridged) {
            if (!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) {
                fail("Update Android System WebView to open this document.")
                return view
            }
            WebViewCompat.addWebMessageListener(view, "perk", setOf(origin)) { source, message, from, main, _ ->
                if (source !== browser || !current() || paused || source.url != url ||
                    message.type != androidx.webkit.WebMessageCompat.TYPE_STRING) return@addWebMessageListener
                val result = bridge.accept(message.data ?: return@addWebMessageListener, main, from.toString(), origin)
                if (result == null) {
                    if (waiting && bridge.phase == WebBridge.Phase.CLOSED) fail("Unsupported bridge version.")
                    return@addWebMessageListener
                }
                when (result.type) {
                    "ready" -> {
                        waiting = false
                        status("ready")
                        update(widget)
                    }
                    "dismiss" -> discard()
                    else -> session.send(widget.id, result.type, result.value)
                }
            }
            registered = true
        }
        status("loading")
        val launch = policy.launch
        if (launch == null) view.loadUrl(url)
        else exchange = scope.launch {
            val cookie = withContext(Dispatchers.IO) {
                try { launch.exchange() } catch (_: Exception) { null }
            }
            if (!awaitingGrant(view)) return@launch
            if (cookie == null) return@launch fail("Request a new document session and try again.")
            try {
                cookies.setCookie(url, cookie) { accepted ->
                    if (awaitingGrant(view)) {
                        if (accepted) view.loadUrl(url)
                        else fail("The browser could not start a private session.")
                    }
                }
            } catch (_: Exception) {
                fail("The browser could not start a private session.")
            }
        }
        return view
    }

    private fun awaitingGrant(view: WebView) = current() && view === browser && profile != null &&
        !dead && loading && bridge.phase == WebBridge.Phase.LOADING

    private fun post(text: String) {
        browser?.postWebMessage(WebMessage(text), Uri.parse(origin))
    }

    fun update(next: ResolvedNode.Widget) {
        widget = next
        if (paused || !current() || bridge.phase != WebBridge.Phase.READY) return
        for ((name, type) in policy.send) {
            val value = next.attrs["value-$name"]
            if (sent.containsKey(name) && sent[name] == value) continue
            val raw = bridge.outgoing(next, name, type) ?: return fail("Invalid or oversized document value.")
            sent[name] = value
            post(raw)
        }
    }

    fun requestLeave(action: () -> Unit) {
        if (proceed != null || !current()) return
        proceed = action
        status("back")
        if (bridge.phase == WebBridge.Phase.READY && !paused) {
            post(bridge.back())
            leaveId = bridge.request
        } else timeout()
    }

    fun timeout() {
        bridge.cancelBack()
        leaveId = null
        offerChoice = proceed != null
    }

    fun stay() {
        proceed = null
        timeout()
    }

    fun retryLeave() {
        val action = proceed ?: return
        stay()
        requestLeave(action)
    }

    fun discard() {
        val action = proceed ?: return
        stay()
        if (current()) action()
    }

    fun invalidate() {
        exchange?.cancel()
        bridge.close()
        proceed = null
    }

    fun release(view: WebView) {
        exchange?.cancel()
        bridge.close()
        browser = null
        if (!dead) {
            if (registered) WebViewCompat.removeWebMessageListener(view, "perk")
            view.stopLoading()
            view.webViewClient = WebViewClient()
        }
        view.destroy()
        profile?.let(DocumentProfiles::release)
        profile = null
    }

    fun fail(message: String, state: String = "failed") {
        if (browser == null || error != null) return
        exchange?.cancel()
        bridge.close()
        loading = false
        waiting = false
        error = message
        timeout()
        status(state)
    }

    fun suspendView() {
        if (browser == null || dead) return
        paused = true
        browser?.onPause()
        status("suspended")
    }

    fun resumeView() {
        if (!paused || dead) return
        paused = false
        browser?.onResume()
        if (!waiting && !loading && error == null) {
            status("ready")
            update(widget)
        }
    }

    override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
        val target = request.url.toString()
        if (request.isForMainFrame && request.hasGesture() && !request.isRedirect &&
            current() && view === browser && !paused && error == null && WebPolicy.origin(target) in policy.external) {
            app.openUrl(target)
        } else if (request.isForMainFrame && request.isRedirect) {
            fail("The page redirected outside its content policy.")
        }
        // All in-view navigations after the host's own load are denied.
        return true
    }

    override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
        fun deny() = WebResourceResponse("text/plain", "UTF-8", 403, "Denied", emptyMap(), null)
        val target = request.url.toString()
        if (request.isForMainFrame && (target.substringBefore('#') != url.substringBefore('#') || request.method != "GET")) return deny()
        val asset = policy.asset
        if (asset == null) return if (WebPolicy.origin(target) == origin) null else deny()
        if (!request.isForMainFrame) return deny()
        val body = try { view.context.assets.open("web/$asset") } catch (_: java.io.IOException) { return deny() }
        val csp = "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'"
        return WebResourceResponse("text/html", "UTF-8", 200, "OK",
            mapOf("Content-Security-Policy" to csp, "Cache-Control" to "no-store"), body)
    }

    override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) {
        if (started || url != this.url) {
            view.stopLoading()
            fail("Unexpected document navigation.")
        }
        started = true
    }

    override fun onPageFinished(view: WebView, url: String) {
        if (!loading || browser !== view || !started || bridge.phase != WebBridge.Phase.LOADING) return
        if (url != this.url || view.url != url) return fail("Unexpected document address.")
        loading = false
        if (policy.bridged) {
            waiting = true
            post(bridge.begin())
        } else status("ready")
    }

    override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) {
        if (request.isForMainFrame) fail("The document could not be loaded.")
    }

    override fun onReceivedHttpError(view: WebView, request: WebResourceRequest, response: WebResourceResponse) {
        if (request.isForMainFrame) fail("The document returned HTTP ${response.statusCode}.")
    }

    override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
        dead = true
        fail("The document renderer stopped.", "lost")
        return true
    }
}
