package dev.perk.ui

import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.*
import dev.perk.core.ResolvedNode.Widget
import java.net.URL
import javax.net.ssl.HttpsURLConnection
import kotlinx.coroutines.*
import kotlin.math.*

private fun worldY(lat: Double) = (1 - asinh(tan(Math.toRadians(lat))) / PI) / 2

@Composable
internal fun MapWidget(w: Widget) {
    val session = LocalSession.current
    val source = w.attr("tiles")?.trimEnd('/')?.takeIf { it.startsWith("https://") } ?: return
    val lat = w.attr("latitude")?.toDoubleOrNull()?.takeIf { abs(it)<=85 } ?: return
    val lon = w.attr("longitude")?.toDoubleOrNull()?.takeIf { abs(it)<=180 } ?: return
    val initial = w.attr("zoom")?.toDoubleOrNull()?.coerceIn(1.0,19.0) ?: 12.0
    var zoom by remember(initial) { mutableDoubleStateOf(initial) }
    var cx by remember(lon) { mutableDoubleStateOf((lon+180)/360) }
    var cy by remember(lat) { mutableDoubleStateOf(worldY(lat)) }
    val userAgent = LocalContext.current.packageName + "/Perk"
    val density = LocalDensity.current.density
    val tile = 256.0 * density
    Column {
        BoxWithConstraints(Modifier.fillMaxWidth().height(260.dp).clipToBounds()
            .pointerInput(lat,lon,initial) {
                detectTransformGestures { _, pan, scale, _ ->
                    val width = 2.0.pow(zoom) * tile
                    cx = (cx - pan.x/width).coerceIn(0.0,1.0)
                    cy = (cy - pan.y/width).coerceIn(0.0,1.0)
                    zoom = (zoom + log2(scale.toDouble())).coerceIn(1.0,19.0)
                }
            }) {
            val z = floor(zoom).toInt()
            val size = tile * 2.0.pow(zoom-z)
            val n = 1 shl z
            val left = constraints.maxWidth/2.0 - cx*n*size
            val top = constraints.maxHeight/2.0 - cy*n*size
            val xs = max(0,floor(-left/size).toInt())..min(n-1,((constraints.maxWidth-left)/size).toInt())
            val ys = max(0,floor(-top/size).toInt())..min(n-1,((constraints.maxHeight-top)/size).toInt())
            for (x in xs) for (y in ys) key(source,z,x,y) {
                val bitmap by produceState<android.graphics.Bitmap?>(null) {
                    value = withContext(Dispatchers.IO) {
                        val connection = URL("$source/$z/$x/$y.png").openConnection() as HttpsURLConnection
                        try {
                            connection.instanceFollowRedirects = false
                            connection.setRequestProperty("User-Agent",userAgent)
                            connection.connectTimeout = 8000
                            connection.readTimeout = 8000
                            if (connection.responseCode == 200) connection.inputStream.use { BitmapFactory.decodeStream(it) } else null
                        } catch (_: java.io.IOException) { null } finally { connection.disconnect() }
                    }
                }
                bitmap?.let { Image(it.asImageBitmap(),null,Modifier.offset {
                    IntOffset((left+x*size).roundToInt(),(top+y*size).roundToInt())
                }.requiredSize((ceil(size)/density).dp),contentScale=ContentScale.FillBounds) }
            }
            val markers = w.attrs["markers"]?.array
            for (point in markers ?: listOf(null)) {
                val label = point?.get("label")?.string ?: w.attr("label").orEmpty()
                val px = point?.get("longitude")?.number ?: lon
                val py = point?.get("latitude")?.number ?: lat
                if (abs(px)>180 || abs(py)>85) continue
                val x = left + (px+180)/360*n*size
                val y = top + worldY(py)*n*size
                if (x < -80*density || x > constraints.maxWidth+80*density || y < 0 || y > constraints.maxHeight) continue
                Button({ session.send(w.id,"select",point?.get("id")?.string ?: label) },
                    Modifier.offset { IntOffset((x-42*density).roundToInt(),(y-24*density).roundToInt()) }) { Text(label) }
            }
            Row {
                TextButton({ zoom = min(19.0, zoom+1) }) { Text("+") }
                TextButton({ zoom = max(1.0, zoom-1) }) { Text("−") }
            }
        }
        Text(w.attr("attribution").orEmpty(),style=MaterialTheme.typography.labelSmall)
    }
}
