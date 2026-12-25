package dev.perk.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.Image
import androidx.compose.ui.graphics.asImageBitmap
import android.graphics.BitmapFactory
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import dev.perk.core.ResolvedNode.Widget
import dev.perk.core.Transfer
import kotlinx.coroutines.*

@Composable
internal fun DownloadWidget(w: Widget) {
    val app = LocalApp.current
    val session = LocalSession.current
    val label = w.attr("label").orEmpty()
    val src = w.attr("src").orEmpty()
    val limit = w.attr("maxBytes")?.toLongOrNull()?.coerceIn(1, 268435456) ?: 67108864L
    key(session, w.id, app.client.tokens.token, app.client.linkHost, src, limit) {
        val file = remember { app.downloads?.file(src, limit) }
        if (file == null) {
            Text("Sign in to download $label")
        } else {
            DownloadControls(w, label, file)
        }
    }
}

@Composable
private fun DownloadControls(w: Widget, label: String, file: Transfer) {
    val app = LocalApp.current
    val session = LocalSession.current
    val owner = LocalLifecycleOwner.current
    val scope = rememberCoroutineScope()
    var state by remember { mutableStateOf(Transfer.State("idle",0.0)) }
    var pending by remember { mutableStateOf<Job?>(null) }
    var photo by remember { mutableStateOf<android.graphics.Bitmap?>(null) }
    var preview by remember { mutableStateOf<String?>(null) }
    var attached by remember { mutableStateOf(true) }
    fun current() = attached && file.current() && app.view.value.stack.lastOrNull() === session
    fun publish(next: Transfer.State) {
        if (!current()) return
        state = next
        session.send(w.id, "status", next.status)
        session.send(w.id, "progress", next.fraction.toString())
    }
    fun perform(action: String) {
        if (!current() || pending?.isActive == true) return
        pending = scope.launch {
            try {
                when (action) {
                    "fetch" -> {
                        publish(state.copy(status = "downloading"))
                        withContext(Dispatchers.IO) {
                            file.fetch { fraction ->
                                withContext(Dispatchers.Main) {
                                    publish(Transfer.State("downloading",fraction))
                                }
                            }
                        }
                    }
                    "open" -> {
                        val image = withContext(Dispatchers.IO) { file.imageData()?.let {
                            val bounds=BitmapFactory.Options().apply { inJustDecodeBounds=true }
                            BitmapFactory.decodeByteArray(it,0,it.size,bounds)
                            bounds.inJustDecodeBounds=false
                            while(maxOf(bounds.outWidth,bounds.outHeight)/bounds.inSampleSize.coerceAtLeast(1)>2048) bounds.inSampleSize=bounds.inSampleSize.coerceAtLeast(1)*2
                            BitmapFactory.decodeByteArray(it,0,it.size,bounds)
                        }}
                        val text = if(image==null) withContext(Dispatchers.IO) { file.preview() } else ""
                        if (current()) {photo=image;preview=text}
                    }
                    "delete" -> withContext(Dispatchers.IO) { file.delete() }
                }
                publish(withContext(Dispatchers.IO) { file.state() })
            } catch (e: CancellationException) {
                if (current()) publish(state.copy(status = "paused"))
                throw e
            } catch (_: Exception) {
                publish(state.copy(status = "failed"))
            } finally {
                pending = null
            }
        }
    }
    fun pause() {
        pending?.cancel()
        file.interrupt()
    }
    DisposableEffect(owner) {
        attached = true
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP) {
                photo = null
                preview = null
                pause()
            }
        }
        owner.lifecycle.addObserver(observer)
        onDispose {
            attached = false
            owner.lifecycle.removeObserver(observer)
            pause()
        }
    }
    LaunchedEffect(file) { perform("check") }
    Column(Modifier.styled(Style(w))) {
        Text("$label: ${state.status}")
        if (state.status == "downloading") {
            LinearProgressIndicator(progress = { state.fraction.toFloat() })
            Button(onClick = ::pause) { Text("Pause $label") }
        } else {
            val ready = state.status == "ready"
            Button(enabled = pending == null, onClick = { perform(if (ready) "open" else "fetch") }) {
                Text(when (state.status) {
                    "ready" -> "Open $label"
                    "paused" -> "Resume $label"
                    "failed" -> "Retry $label"
                    else -> "Download $label"
                })
            }
            if (state.status != "idle") OutlinedButton(enabled = pending == null, onClick = { perform("delete") }) {
                Text("Delete $label")
            }
        }
        preview?.let { text ->
            AlertDialog(onDismissRequest = { preview = null }, title = { Text(label) },
                text = { photo?.let { Image(it.asImageBitmap(),label) } ?: Text(text, Modifier.verticalScroll(rememberScrollState())) },
                confirmButton = { TextButton(onClick = { preview = null }) { Text("Close") } })
        }
    }
}
