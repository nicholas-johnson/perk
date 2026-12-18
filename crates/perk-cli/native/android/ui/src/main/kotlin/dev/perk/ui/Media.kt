package dev.perk.ui

import android.net.Uri
import android.widget.VideoView
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import dev.perk.core.ResolvedNode.Widget

/** No autoplay or background playback. Never attach session credentials to media. */
@Composable
internal fun MediaWidget(w: Widget) {
    val url = LocalApp.current.client.url(w.attr("src").orEmpty())
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val label = w.attr("label").orEmpty()
    val video = w.widget == "Video"
    val uri = Uri.parse(url)
    if (uri.scheme != "https" || uri.host == null || uri.userInfo != null) {
        Text("$label unavailable")
        return
    }
    key(url, owner, context) {
        var playing by remember { mutableStateOf(false) }
        var failed by remember { mutableStateOf(false) }
        val view = remember { VideoView(context) }
        DisposableEffect(view) {
            val observer = LifecycleEventObserver { _, event ->
                if (event == Lifecycle.Event.ON_PAUSE) {
                    view.pause()
                    playing = false
                }
            }
            owner.lifecycle.addObserver(observer)
            onDispose {
                owner.lifecycle.removeObserver(observer)
                view.setOnCompletionListener(null)
                view.setOnErrorListener(null)
                view.stopPlayback()
            }
        }
        Column(Modifier.styled(Style(w))) {
            AndroidView(factory = {
                view.apply {
                    contentDescription = label
                    setOnCompletionListener { playing = false }
                    setOnErrorListener { _, _, _ -> failed = true; playing = false; true }
                    setVideoURI(uri)
                }
            }, modifier = Modifier.fillMaxWidth().height(if (video) 200.dp else 1.dp))
            if (failed) Text("$label unavailable") else OutlinedButton({
                if (playing) view.pause() else view.start()
                playing = !playing
            }) { Text(if (playing) "Pause $label" else "Play $label") }
        }
    }
}
