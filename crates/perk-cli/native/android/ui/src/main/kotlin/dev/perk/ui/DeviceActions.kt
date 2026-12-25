package dev.perk.ui

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.location.LocationManager
import android.os.CancellationSignal
import android.provider.CalendarContract
import android.view.HapticFeedbackConstants
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.ContextCompat
import androidx.core.location.LocationManagerCompat
import dev.perk.core.Json
import dev.perk.core.outcome
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.withTimeoutOrNull

internal class DeviceActions(private val activity: ComponentActivity) {
    private var pending: CompletableDeferred<Boolean>? = null
    private val permission = activity.registerForActivityResult(ActivityResultContracts.RequestPermission()) {
        pending?.complete(it)
        pending = null
    }

    fun dispose() { pending?.complete(false); pending = null }

    suspend fun run(name: String, args: List<Json>): Json {
        if (activity.isFinishing || activity.isDestroyed) return outcome("cancelled")
        val input = args.firstOrNull()
        return try {
            when (name) {
                "copy" -> {
                    val text = input?.string ?: return outcome("invalid")
                    activity.getSystemService(ClipboardManager::class.java)?.setPrimaryClip(ClipData.newPlainText("Text", text))
                        ?: return outcome("unavailable")
                    outcome("success")
                }
                "share" -> {
                    val send = Intent(Intent.ACTION_SEND).setType("text/plain")
                        .putExtra(Intent.EXTRA_TEXT, input?.string ?: return outcome("invalid"))
                    activity.startActivity(Intent.createChooser(send, null))
                    outcome("presented")
                }
                "calendar" -> {
                    val title = input?.get("title")?.string ?: return outcome("invalid")
                    val start = input["start"]?.number?.toLong() ?: return outcome("invalid")
                    val end = input["end"]?.number?.toLong() ?: return outcome("invalid")
                    if (end <= start) return outcome("invalid")
                    activity.startActivity(Intent(Intent.ACTION_INSERT, CalendarContract.Events.CONTENT_URI)
                        .putExtra(CalendarContract.Events.TITLE, title)
                        .putExtra(CalendarContract.EXTRA_EVENT_BEGIN_TIME, start)
                        .putExtra(CalendarContract.EXTRA_EVENT_END_TIME, end))
                    outcome("presented")
                }
                "haptic" -> outcome(if (activity.window.decorView.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)) "success" else "unavailable")
                "location" -> location()
                else -> outcome("unavailable")
            }
        } catch (_: SecurityException) { outcome("denied") }
          catch (_: android.content.ActivityNotFoundException) { outcome("unavailable") }
    }

    @android.annotation.SuppressLint("MissingPermission")
    private suspend fun location(): Json {
        val coarse = Manifest.permission.ACCESS_COARSE_LOCATION
        if (activity.checkSelfPermission(coarse) != PackageManager.PERMISSION_GRANTED) {
            if (pending != null) return outcome("unavailable")
            val result = CompletableDeferred<Boolean>()
            pending = result
            permission.launch(coarse)
            if (!result.await()) return outcome("denied")
        }
        val manager = activity.getSystemService(LocationManager::class.java) ?: return outcome("unavailable")
        if (!manager.isProviderEnabled(LocationManager.NETWORK_PROVIDER)) return outcome("unavailable")
        val signal = CancellationSignal()
        val reading = CompletableDeferred<Json>()
        return try {
            LocationManagerCompat.getCurrentLocation(manager, LocationManager.NETWORK_PROVIDER, signal,
                ContextCompat.getMainExecutor(activity)) { point ->
                reading.complete(if (point == null) outcome("unavailable") else outcome("success", Json.Obj(mapOf(
                    "latitude" to Json.Num(point.latitude), "longitude" to Json.Num(point.longitude),
                    "accuracy" to Json.Num(point.accuracy.toDouble())
                ))))
            }
            withTimeoutOrNull(30000) { reading.await() } ?: outcome("unavailable")
        } finally { signal.cancel() }
    }
}
