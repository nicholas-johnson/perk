package dev.perk.ui

import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaPlayer
import android.net.Uri
import android.widget.VideoView
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import dev.perk.core.ResolvedNode.Widget
import kotlinx.coroutines.delay

/** No autoplay or background playback. Never attach session credentials to media. */
@Composable
internal fun MediaWidget(w: Widget) {
    val url = LocalApp.current.client.url(w.attr("src").orEmpty())
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val label = w.attr("label").orEmpty()
    val uri = Uri.parse(url)
    if (uri.scheme != "https" || uri.host == null || uri.userInfo != null) {
        Text("$label unavailable")
        return
    }
    if (w.widget == "Audio") {
        val session = LocalSession.current
        key(session, w.id, url, owner) {
            var attempt by remember { mutableIntStateOf(0) }
            key(attempt) { AudioWidget(w, url, label) { attempt++ } }
        }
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
            }, modifier = Modifier.fillMaxWidth().height(200.dp))
            if (failed) Text("$label unavailable") else OutlinedButton({
                if (playing) view.pause() else view.start()
                playing = !playing
            }) { Text(if (playing) "Pause $label" else "Play $label") }
        }
    }
}

private fun clock(ms: Int): String {
    val seconds = ms / 1000
    return "${seconds / 60}:${(seconds % 60).toString().padStart(2, '0')}"
}

@Composable
private fun AudioWidget(w: Widget, url: String, label: String, retry: () -> Unit) {
    val session = LocalSession.current
    val owner = LocalLifecycleOwner.current
    val audio = LocalContext.current.getSystemService(AudioManager::class.java)
    val attributes = remember { AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).build() }
    val player = remember { MediaPlayer().apply { setAudioAttributes(attributes) } }
    var status by remember { mutableStateOf("loading") }
    var duration by remember { mutableIntStateOf(0) }
    var position by remember { mutableIntStateOf(0) }
    var preview by remember { mutableStateOf<Int?>(null) }
    var seeking by remember { mutableStateOf(false) }
    var queuedSeek by remember { mutableStateOf<Int?>(null) }
    val target = w.attr("seek")?.toDoubleOrNull()

    fun transition(next: String, event: String? = null) {
        status = next
        session.send(w.id, "status", next)
        if (event != null) session.send(w.id, event)
    }
    fun update(ms: Int) {
        position = ms.coerceIn(0, if (duration > 0) duration else Int.MAX_VALUE)
        session.send(w.id, "timeupdate", (position / 1000.0).toString())
        if (duration > 0) session.send(w.id, "progress", (position.toDouble() / duration).toString())
    }
    fun pause() {
        if (status == "playing") {
            player.pause()
            if (!seeking) update(player.currentPosition)
            transition("paused", "pause")
        }
    }
    fun seek(ms: Int) {
        if (duration <= 0 || status == "error") return
        if (status == "ended") transition("paused")
        val destination = ms.coerceIn(0, duration)
        preview = destination
        // MediaPlayer callbacks carry no request ID. Keep only the latest pending destination.
        if (seeking) {
            queuedSeek = destination
            return
        }
        seeking = true
        player.seekTo(destination.toLong(), MediaPlayer.SEEK_CLOSEST)
    }

    val focus = remember(player) {
        AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(attributes)
            .setOnAudioFocusChangeListener { change -> if (change < 0) pause() }
            .build()
    }
    DisposableEffect(player) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_PAUSE) pause()
        }
        owner.lifecycle.addObserver(observer)
        transition("loading")
        player.setOnPreparedListener {
            duration = it.duration.coerceAtLeast(0)
            transition("ready")
            if (duration > 0) session.send(w.id, "durationchange", (duration / 1000.0).toString())
        }
        player.setOnSeekCompleteListener {
            if (seeking && status != "error") {
                seeking = false
                val next = queuedSeek
                if (next != null) {
                    queuedSeek = null
                    seek(next)
                    return@setOnSeekCompleteListener
                }
                preview = null
                update(it.currentPosition)
                session.send(w.id, "seeked", (position / 1000.0).toString())
            }
        }
        player.setOnCompletionListener {
            if (status != "error") {
                update(if (duration > 0) duration else it.currentPosition)
                transition("ended", "ended")
            }
        }
        player.setOnErrorListener { _, _, _ ->
            transition("error", "error")
            true
        }
        try {
            player.setDataSource(url)
            player.prepareAsync()
        } catch (_: java.io.IOException) {
            transition("error", "error")
        } catch (_: IllegalArgumentException) {
            transition("error", "error")
        }
        onDispose {
            owner.lifecycle.removeObserver(observer)
            audio?.abandonAudioFocusRequest(focus)
            player.release()
        }
    }

    LaunchedEffect(target, duration) {
        if (target != null && target.isFinite() && target >= 0) seek((target * 1000).toInt())
    }
    LaunchedEffect(status) {
        if (status != "playing") audio?.abandonAudioFocusRequest(focus)
        while (status == "playing") {
            if (!seeking) update(player.currentPosition)
            delay(500)
        }
    }

    Column(Modifier.styled(Style(w))) {
        if (status == "error") {
            OutlinedButton(onClick = retry) { Text("Retry $label") }
        } else {
            OutlinedButton(onClick = {
                if (status == "playing") pause()
                else if (audio?.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
                    player.start()
                    transition("playing", "play")
                }
            }, enabled = status != "loading") {
                Text(if (status == "playing") "Pause $label" else "Play $label")
            }
            if (duration > 0) {
                Slider(
                    value = (preview ?: position).toFloat(),
                    onValueChange = { preview = it.toInt() },
                    onValueChangeFinished = { preview?.let { seek(it) } },
                    valueRange = 0f..duration.toFloat(),
                    modifier = Modifier.semantics { contentDescription = "Seek $label" }
                )
            }
            Text("${clock(preview ?: position)} / ${if (duration > 0) clock(duration) else "--:--"}")
        }
    }
}
