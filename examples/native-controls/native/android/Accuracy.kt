package dev.perk.ui

import android.Manifest.permission.ACCESS_COARSE_LOCATION
import android.content.pm.PackageManager
import android.location.LocationManager
import android.os.CancellationSignal
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import androidx.core.location.LocationManagerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlin.math.ceil

@Composable
internal fun Accuracy(input: PerkAccuracy) {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var request by remember { mutableStateOf<CancellationSignal?>(null) }
    var waiting by remember { mutableStateOf(false) }

    fun read() {
        val manager = context.getSystemService(LocationManager::class.java)
        val token = CancellationSignal()
        request = token
        try {
            LocationManagerCompat.getCurrentLocation(
                manager, LocationManager.NETWORK_PROVIDER, token, ContextCompat.getMainExecutor(context)
            ) { location ->
                if (request !== token) return@getCurrentLocation
                request = null
                if (location != null && location.hasAccuracy()) {
                    input.on_reading(ceil(location.accuracy.toDouble()))
                    input.on_status("Ready")
                } else input.on_status("Location unavailable")
            }
        } catch (_: SecurityException) {
            request = null
            input.on_status("Location permission denied")
        } catch (_: IllegalArgumentException) {
            request = null
            input.on_status("Location unavailable")
        }
    }

    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (waiting) {
            waiting = false
            if (granted) read() else input.on_status("Location permission denied")
        }
    }
    DisposableEffect(lifecycle) {
        fun stop() {
            waiting = false
            val token = request
            request = null
            token?.cancel()
        }
        val observer = LifecycleEventObserver { _, event -> if (event == Lifecycle.Event.ON_STOP) stop() }
        lifecycle.addObserver(observer)
        onDispose {
            lifecycle.removeObserver(observer)
            stop()
        }
    }
    Button(enabled = !waiting && request == null, onClick = {
        if (context.checkSelfPermission(ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED) {
            read()
        } else {
            waiting = true
            permission.launch(ACCESS_COARSE_LOCATION)
        }
    }) { Text(input.prop_label) }
}
