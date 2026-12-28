package dev.perk.ui

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.NavigationBar
import androidx.compose.runtime.collectAsState
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import dev.perk.core.AppModel

/** A browser selector avoids sending a web-only App Link straight back to Perk. */
internal fun Context.browse(url: String) {
    val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url)).apply {
        selector = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_APP_BROWSER)
        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }
    try {
        startActivity(intent)
    } catch (_: ActivityNotFoundException) {
        // Never fall back to an embedded document for authentication.
    }
}

internal fun AppModel.receive(intent: Intent) {
    if (intent.action == "dev.perk.REMINDER") {
        intent.getStringExtra("route")?.let { openReminder(it) }
    } else if (intent.action == Intent.ACTION_VIEW) {
        intent.dataString?.let { deliver(it) }
    } else {
        intent.getStringExtra("url")?.let { deliver(it, notification = true) }
    }
}

@Composable
internal fun TabLayout(app: AppModel, index: Int, screen: @Composable () -> Unit) {
    val tabs = app.config.navigation.tabs
    val view = app.view.collectAsState().value.stack.last().view.collectAsState().value
    if (tabs.isEmpty() || view.appearance("tabBar") == "hidden") {
        screen()
        return
    }
    Column {
        Box(Modifier.fillMaxWidth().weight(1f)) { screen() }
        NavigationBar(containerColor = barColors(view).surface, contentColor = barColors(view).onSurface) {
            for ((i, tab) in tabs.withIndex()) {
                NavigationBarItem(
                    selected = i == index,
                    onClick = { app.selectTab(i) },
                    icon = { Text(tab.label, maxLines = 1) },
                )
            }
        }
    }
}
