package dev.perk.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.unit.IntSize
import dev.perk.core.ResolvedNode

@Composable
internal fun ZoomImage(w: ResolvedNode.Widget) {
    val app = LocalApp.current
    val session = LocalSession.current
    val style = Style(w)
    val alt = w.attr("alt").orEmpty()
    val src = w.attr("src").orEmpty()
    val fallback = w.attr("fallback").orEmpty()
    val attempt = w.attr("attempt") ?: "0"
    val bound = w.attr("scale")?.toFloatOrNull() ?: 1f
    var bitmap by remember(src, fallback, attempt) { mutableStateOf<ImageBitmap?>(null) }
    var loading by remember(src, fallback, attempt) { mutableStateOf(true) }
    LaunchedEffect(src, fallback, attempt) {
        loading = true
        bitmap = null
        var loaded = if (src.isBlank()) null else Images.load(app.client.url(src))
        var usedFallback = false
        if (loaded == null && fallback.isNotEmpty() && fallback != src) {
            loaded = Images.load(app.client.url(fallback))
            usedFallback = loaded != null
        }
        bitmap = loaded?.asImageBitmap()
        loading = false
        when {
            bitmap == null && w.handles("error") -> session.send(w.id, "error")
            usedFallback && w.handles("fallback") -> session.send(w.id, "fallback")
        }
    }
    Box(Modifier.styled(style, growsByDefault = true).fillMaxSize(), contentAlignment = Alignment.Center) {
        val art = bitmap
        when {
            loading -> CircularProgressIndicator()
            art == null -> Unit
            else -> ZoomCanvas(art, alt, bound) { next ->
                if (w.handles("input")) session.send(w.id, "input", next.toString())
            }
        }
    }
}

@Composable
private fun ZoomCanvas(art: ImageBitmap, alt: String, bound: Float, onScale: (Float) -> Unit) {
    var area by remember { mutableStateOf(IntSize.Zero) }
    var scale by remember(area) { mutableFloatStateOf(bound.coerceIn(1f, 5f)) }
    var offset by remember(area) { mutableStateOf(Offset.Zero) }
    fun clamp(value: Float) = value.coerceIn(1f, 5f)
    fun apply(next: Float, reset: Boolean) {
        scale = clamp(next)
        if (reset || scale == 1f) offset = Offset.Zero
        onScale(scale)
    }
    LaunchedEffect(bound, area) {
        val next = clamp(bound)
        if (next != scale) {
            scale = next
            if (next == 1f) offset = Offset.Zero
        }
    }
    Box(
        Modifier.fillMaxSize().clipToBounds().onSizeChanged { area = it }
            .pointerInput(area, art) {
                detectTransformGestures { centroid, pan, zoom, _ ->
                    val next = clamp(scale * zoom)
                    val fit = minOf(area.width.toFloat() / art.width, area.height.toFloat() / art.height)
                    val maxX = maxOf(0f, (art.width * fit * next - area.width) / 2f)
                    val maxY = maxOf(0f, (art.height * fit * next - area.height) / 2f)
                    val pivot = centroid - Offset(area.width / 2f, area.height / 2f)
                    val delta = pivot + (offset - pivot) * (next / scale) + pan
                    offset = Offset(delta.x.coerceIn(-maxX, maxX), delta.y.coerceIn(-maxY, maxY))
                    scale = next
                    onScale(scale)
                }
            }.pointerInput(area) {
                detectTapGestures(onDoubleTap = { apply(if (scale > 1f) 1f else 2.5f, true) })
            },
    ) {
        Image(
            art, alt.ifEmpty { null },
            Modifier.fillMaxSize().graphicsLayer {
                scaleX = scale
                scaleY = scale
                translationX = offset.x
                translationY = offset.y
            },
            contentScale = ContentScale.Fit,
        )
    }
}
