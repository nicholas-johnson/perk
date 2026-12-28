package dev.perk.ui

import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import dev.perk.core.NativeMount
import dev.perk.core.Json
import dev.perk.core.encoded
import androidx.compose.runtime.rememberCoroutineScope
import dev.perk.core.ResolvedNode
import kotlinx.coroutines.launch

private fun <T> nativeList(raw: Json?, decode: (Json) -> T?): List<T>? =
    raw?.array?.map { decode(it) ?: return null }

internal fun installCustomActions(app: dev.perk.core.AppModel) {
    app.makeService = { app, session, name ->
        when (name) {
            // App services
            else -> null
        }
    }
    // App actions
}

// App input types

/** A retained callback's scope is cancelled when the view leaves composition. */
@Composable
internal fun NativeHost(w: ResolvedNode.Widget) {
    key(w.id, w.attr("name")) {
        val scope = rememberCoroutineScope()
        val session = LocalSession.current
        val mount = remember { NativeMount() }
        DisposableEffect(mount) { onDispose { mount.dispose() } }
        val emit: (String, String) -> Unit = { event, value ->
            scope.launch { mount.deliver { session.send(w.id, event, value) } }
        }
        val invalid = w.attr("invalidProperty")
        if (invalid != null) Text("Invalid property: $invalid")
        else when (w.attr("name")) {
            // App registrations
            else -> Text("Native view unavailable")
        }
    }
}
