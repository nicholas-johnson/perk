package dev.perk.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.perk.core.ResolvedNode
import dev.perk.core.ScreenSession
import kotlinx.coroutines.launch

internal fun ScreenSession.View.appearance(name: String): String? =
    resolved.services.lastOrNull { it.widget == "Appearance" && it.has(name) }?.attr(name)
        ?: (resolved.tree.firstOrNull() as? ResolvedNode.Widget)?.attr(name)

@Composable
internal fun barColors(view: ScreenSession.View) = when (view.appearance("barScheme")) {
    "dark" -> androidx.compose.material3.darkColorScheme()
    "light" -> androidx.compose.material3.lightColorScheme()
    else -> MaterialTheme.colorScheme
}

/** One screen of the navigation stack, under its top bar. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ScreenView(session: ScreenSession, canGoBack: Boolean, onBack: () -> Unit) {
    val view by session.view.collectAsState()
    val configuration = androidx.compose.ui.platform.LocalConfiguration.current
    val width = configuration.screenWidthDp
    val root = view.resolved.tree.singleOrNull() as? ResolvedNode.Widget
    NamedTheme(root?.attr("theme")?.let { LocalApp.current.config.themes[it] }) {
        ThemedScreen(session, view, root, configuration.fontScale, width, canGoBack, onBack)
    }
}

@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
private fun ThemedScreen(session: ScreenSession, view: ScreenSession.View, root: ResolvedNode.Widget?,
                         fontScale: Float, width: Int, canGoBack: Boolean, onBack: () -> Unit) {
    val detail = if (session.compact(width) || fontScale >= 1.5f) {
        root?.children?.filterIsInstance<ResolvedNode.Widget>()?.firstOrNull { it.widget == "SplitView" && it.has("open") }
    } else null
    val back = if (detail == null) onBack else ({ session.send(detail.id, "input", "false") })
    androidx.activity.compose.BackHandler(enabled = detail != null, onBack = back)
    val showBack = canGoBack || detail != null
    androidx.compose.runtime.LaunchedEffect(session, width) { session.resize(width) }
    val title = view.title
    val tools = root?.children?.filterIsInstance<ResolvedNode.Widget>()?.filter { it.widget == "Toolbar" }.orEmpty()
    Scaffold(
        topBar = {
            if (view.appearance("navigationBar") != "hidden" && (title != null || showBack || tools.isNotEmpty())) {
                val scheme = barColors(view)
                TopAppBar(
                    colors = androidx.compose.material3.TopAppBarDefaults.topAppBarColors(
                        containerColor = scheme.surface, titleContentColor = scheme.onSurface,
                        navigationIconContentColor = scheme.onSurface, actionIconContentColor = scheme.onSurface),
                    title = { Text(title ?: "", maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    actions = {
                        CompositionLocalProvider(LocalSession provides session, LocalPosting provides view.posting) {
                            for (toolbar in tools) Nodes(toolbar.children)
                        }
                    },
                    navigationIcon = {
                        if (showBack) {
                            IconButton(onClick = back) { Icon(BackArrow, contentDescription = "Back") }
                        }
                    },
                )
            }
        },
    ) { inner ->
        Box(Modifier.fillMaxSize().padding(inner).consumeWindowInsets(inner).imePadding()) {
            CompositionLocalProvider(LocalSession provides session, LocalPosting provides view.posting) {
                when (val phase = view.phase) {
                    ScreenSession.Phase.Loading -> Box(Modifier.fillMaxSize().semantics { contentDescription = session.message("loading", "Loading") }, contentAlignment = Alignment.Center) {
                        CircularProgressIndicator()
                    }
                    is ScreenSession.Phase.Failed -> Notice(session.message("error", "Something went wrong"), phase.message, session.message("retry", "Retry")) { session.retry() }
                    ScreenSession.Phase.NotFound -> if (view.resolved.tree.isEmpty()) Notice("Not found", "This screen does not exist.") else ScreenBody(session, view)
                    ScreenSession.Phase.Ready -> ScreenBody(session, view)
                }
            }
        }
    }
}

/** A message that takes the whole screen, with one thing to do about it. */
@Composable
internal fun Notice(title: String, message: String, action: String? = null, onAction: () -> Unit = {}) {
    Column(
        Modifier.fillMaxSize().padding(32.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(title, Modifier.semantics { heading() }, style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center)
        Text(message, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
        if (action != null) Button(onClick = onAction) { Text(action) }
    }
}

/**
 * The `<Screen>` widget: a column that fills the screen.
 *
 * A screen scrolls as a whole. One that holds a `<List>`, a `<Scroll>`,
 * a `<WebView>`, or an `<Image zoom>` does not, because those need the
 * room that is left.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ScreenBody(session: ScreenSession, view: ScreenSession.View) {
    val tree = view.resolved.tree
    // The `<Screen>` at the top of the tree, when it is the only thing there.
    val screen = (tree.singleOrNull() as? ResolvedNode.Widget)?.takeIf { it.widget == "Screen" }
    val style = screen?.let { Style(it) } ?: Style.NONE
    val align = style.word("align") ?: "stretch"
    val column: @Composable (Modifier) -> Unit = { modifier ->
        WithText(style) {
            val frame = style.number("max-width")?.let {
                modifier.wrapContentWidth().widthIn(max = it.dp).fillMaxWidth()
            } ?: modifier
            Flex(vertical = true, gap = style.gap, align = align, justify = style.word("justify") ?: "start", modifier = frame.padding(style.padding)) {
                CompositionLocalProvider(LocalVertical provides true) {
                    Nodes(screen?.children?.filterNot { it is ResolvedNode.Widget && it.widget == "Toolbar" } ?: tree)
                }
            }
        }
    }
    val app = LocalApp.current
    val owner = androidx.lifecycle.compose.LocalLifecycleOwner.current
    var resumed by remember { mutableStateOf(owner.lifecycle.currentState.isAtLeast(androidx.lifecycle.Lifecycle.State.RESUMED)) }
    DisposableEffect(owner) {
        val observer = androidx.lifecycle.LifecycleEventObserver { _, _ ->
            resumed = owner.lifecycle.currentState.isAtLeast(androidx.lifecycle.Lifecycle.State.RESUMED)
        }
        owner.lifecycle.addObserver(observer)
        onDispose { owner.lifecycle.removeObserver(observer) }
    }
    val visible = resumed && app.view.collectAsState().value.stack.lastOrNull() === session
    var wasActive by remember { mutableStateOf(false) }
    LaunchedEffect(visible, screen?.id) {
        val root = screen ?: return@LaunchedEffect
        if (root.handles("foreground")) session.send(root.id, "foreground", if (visible) "true" else "false")
        if (visible && !wasActive && root.handles("resume")) session.send(root.id, "resume")
        wasActive = visible
    }
    Box(Modifier.fillMaxSize().background(style.background() ?: MaterialTheme.colorScheme.surface)) {
        if (session.scrollsItself) {
            column(Modifier.fillMaxSize())
        } else if (session.loadsData) {
            val scope = rememberCoroutineScope()
            var refreshing by remember { mutableStateOf(false) }
            PullToRefreshBox(
                isRefreshing = refreshing,
                onRefresh = {
                    scope.launch {
                        refreshing = true
                        session.refresh()
                        refreshing = false
                    }
                },
                modifier = Modifier.fillMaxSize(),
            ) {
                Box(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) { column(Modifier.fillMaxWidth()) }
            }
        } else {
            Box(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) { column(Modifier.fillMaxWidth()) }
        }
    }
}
