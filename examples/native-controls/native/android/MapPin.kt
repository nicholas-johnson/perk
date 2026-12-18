package dev.perk.ui

import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext

// Delegate to the user's map app. No embedded tile provider or API key.
@Composable
internal fun MapPin(input: PerkMapPin) {
    val context = LocalContext.current
    val point = "${input.prop_latitude},${input.prop_longitude}"
    var unavailable by remember(point) { mutableStateOf(false) }
    if (input.prop_latitude !in -90.0..90.0 || input.prop_longitude !in -180.0..180.0) return
    Button(onClick = {
        val query = Uri.encode("$point(${input.prop_label})")
        try {
            context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("geo:$point?q=$query")))
        } catch (_: ActivityNotFoundException) { unavailable = true }
    }) { Text("Open ${input.prop_label} in Maps") }
    if (unavailable) Text("No maps app available. Coordinates: $point")
}
