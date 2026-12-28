package dev.perk.ui

import android.app.Application
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.lifecycle.AndroidViewModel
import dev.perk.core.AppConfig
import dev.perk.core.AppModel
import dev.perk.core.DevWatcher
import dev.perk.core.Json
import dev.perk.core.Manifest
import dev.perk.core.ScreenSession

/**
 * The whole app. `perk native` generates a project whose only activity is
 * this one.
 *
 * It reads two files from the app's assets, both written by `perk native`:
 * `screens.json`, every screen the Perk compiler produced, and `perk.json`,
 * the settings from `[native]` in `perk.toml`.
 */
class PerkActivity : ComponentActivity() {
    private val holder: PerkHolder by viewModels()
    private val actions = DeviceActions(this)
    override fun onDestroy() {
        actions.dispose()
        super.onDestroy()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val context = applicationContext
        holder.app?.transferService = { active ->
            val service = Intent(context, PerkTransferService::class.java)
            // A denied background start leaves a resumable operation in the outbox.
            runCatching { if (active) context.startForegroundService(service) else context.stopService(service) }
        }
        holder.app?.platformHost = java.lang.ref.WeakReference<Any>(this)
        holder.app?.let { if (it.makeService == null) installCustomActions(it) }
        holder.app?.view?.value?.stack?.lastOrNull()?.updateServices()
        holder.app?.deviceAction = actions::run
        holder.app?.resetDeviceSessions = actions::reset
        if (savedInstanceState == null) holder.app?.receive(intent)
        setContent {
            PerkTheme(holder.accent) {
                Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surface) {
                    val app = holder.app
                    if (app != null) PerkRoot(app) else Notice("This app is not set up", holder.problem ?: "")
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        holder.app?.receive(intent)
    }

    override fun onPause() {
        holder.app?.serviceForeground = false
        super.onPause()
    }

    override fun onResume() {
        super.onResume()
        holder.app?.serviceForeground = true
    }

    override fun onStop() {
        holder.app?.suspendPolling()
        holder.app?.flushPreferences()
        super.onStop()
    }

    override fun onStart() {
        super.onStart()
        // Back from the background: what the screen shows may be stale.
        holder.app?.resumeIfSuspended()
    }
}

/** Keeps the running app while the activity is rebuilt, as when the phone turns. */
class PerkHolder(application: Application) : AndroidViewModel(application) {
    val app: AppModel?

    /** Why the app could not start, when it could not. */
    val problem: String?

    /** `[native] accent`, when it is set. */
    val accent: Color?

    init {
        var app: AppModel? = null
        var problem: String? = null
        var accent: Color? = null
        try {
            fun read(name: String): Json {
                val text = try {
                    application.assets.open("$name.json").use { it.readBytes() }.toString(Charsets.UTF_8)
                } catch (e: java.io.IOException) {
                    throw IllegalStateException("$name.json is missing from the app. Build it again with `perk native`.")
                }
                return Json.parse(text)
            }
            val settings = read("perk")
            accent = parseColor(settings["accent"]?.string)
            // Only a build that can be debugged talks to a dev server.
            val debuggable = application.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
            val config = AppConfig.of(settings, allowDev = debuggable)
            app = AppModel(
                config, Manifest(read("screens")), KeystoreTokenStore(application),
                preferences = LocalPreferences(application),
                installationDirectory = application.noBackupFilesDir,
            )
            app.openBrowser = { url -> application.browse(url) }
            app.openUrl = { url ->
                try {
                    application.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                } catch (e: ActivityNotFoundException) {
                    // Nothing on this phone opens the link.
                }
            }
        } catch (e: Exception) {
            problem = e.message ?: e.toString()
        }
        this.app = app
        this.problem = problem
        this.accent = accent
    }

    override fun onCleared() {
        app?.close()
    }
}

/** The navigation stack, drawn from the app model. */
@Composable
private fun PerkRoot(app: AppModel) {
    val view by app.view.collectAsState()
    CompositionLocalProvider(LocalApp provides app) {
        val update = view.updateRequired
        if (update != null) {
            Notice("Update required", update)
        } else {
            InstallPush(app)
            val states = rememberSaveableStateHolder()
            val depth = view.stack.size
            val top = view.stack.last()
            BackHandler(enabled = depth > 1) { app.pop(depth - 1) }
            TabLayout(app, view.tab) {
                AnimatedContent(
                    targetState = Front(top, depth),
                    transitionSpec = {
                        when {
                            // A new screen comes in from the side the text ends on.
                            targetState.depth > initialState.depth -> (slideInHorizontally { it / 3 } + fadeIn()) togetherWith fadeOut()
                            targetState.depth < initialState.depth -> fadeIn() togetherWith (slideOutHorizontally { it / 3 } + fadeOut())
                            else -> fadeIn() togetherWith fadeOut()
                        }
                    },
                    contentKey = { it.session.id },
                    label = "screen",
                ) { front ->
                    // A screen that is covered keeps where it was scrolled to.
                    states.SaveableStateProvider(front.session.id) {
                        ScreenView(front.session, canGoBack = front.depth > 1, onBack = { app.pop(front.depth - 1) })
                    }
                }
            }
            val ids = app.retainedIds()
            val known = remember { HashSet<String>() }
            LaunchedEffect(ids) {
                for (gone in known - ids.toSet()) states.removeState(gone)
                known.clear()
                known.addAll(ids)
            }
        }
        if (view.confirmingLeave) {
            AlertDialog(
                onDismissRequest = { app.answerLeave(false) },
                confirmButton = { TextButton(onClick = { app.answerLeave(true) }) { Text("Leave") } },
                dismissButton = { TextButton(onClick = { app.answerLeave(false) }) { Text("Stay") } },
                title = { Text("Leave without saving?") },
            )
        }
        val alert = view.alert
        if (alert != null) {
            AlertDialog(
                onDismissRequest = { app.dismissAlert() },
                confirmButton = { TextButton(onClick = { app.dismissAlert() }) { Text("OK") } },
                title = { Text("Something went wrong") },
                text = { Text(alert) },
            )
        }
    }
    LaunchedEffect(app) {
        if (app.config.dev) DevWatcher(app).run()
    }
}

/** The screen in front, and how many screens there are. */
private data class Front(val session: ScreenSession, val depth: Int)
