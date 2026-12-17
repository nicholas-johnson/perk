package dev.perk.ui

import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import dev.perk.core.NativeMount
import androidx.compose.runtime.rememberCoroutineScope
import dev.perk.core.ResolvedNode
import kotlinx.coroutines.launch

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
        when (w.attr("name")) {
            // App registrations
            else -> Text("Native view unavailable")
        }
    }
}
