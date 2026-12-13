package dev.perk.core

import java.net.HttpURLConnection
import java.net.URL
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext
import kotlin.coroutines.coroutineContext

/**
 * Redraws a debug app when `perk dev` rebuilds.
 *
 * The dev server holds an event stream open at `/_perk/dev/events` and names
 * its build in the first frame. A rebuild restarts the server, the stream
 * ends, and the next one names a new build. The watcher then reads the new
 * screens from `/_perk/dev/native/screens.json`.
 *
 * A release build never runs this, and a production server has neither URL.
 */
class DevWatcher(private val app: AppModel) {
    /** Runs until its coroutine is cancelled. Call it on the main thread. */
    suspend fun run() {
        // The app may have been built before the last change to a screen.
        loadScreens()
        var seen: String? = null
        while (coroutineContext.isActive) {
            try {
                withContext(Dispatchers.IO) {
                    val connection = URL(app.config.server + "/_perk/dev/events").openConnection() as HttpURLConnection
                    connection.connectTimeout = 2_000
                    // The stream is quiet between builds.
                    connection.readTimeout = 0
                    try {
                        var event = ""
                        connection.inputStream.bufferedReader().useLines { lines ->
                            for (line in lines) {
                                if (line.startsWith("event:")) {
                                    event = line.substring(6).trim()
                                } else if (line.startsWith("data:") && event == "build") {
                                    val build = line.substring(5).trim()
                                    if (seen != null && seen != build) {
                                        withContext(Dispatchers.Main) { loadScreens() }
                                    }
                                    seen = build
                                }
                            }
                        }
                    } finally {
                        connection.disconnect()
                    }
                }
            } catch (e: java.io.IOException) {
                // The server is restarting. Try again shortly.
            }
            delay(400)
        }
    }

    private suspend fun loadScreens() {
        val manifest = withContext(Dispatchers.IO) {
            try {
                val connection = URL(app.config.server + "/_perk/dev/native/screens.json").openConnection() as HttpURLConnection
                connection.connectTimeout = 2_000
                connection.readTimeout = 10_000
                try {
                    if (connection.responseCode != 200) null else Manifest(Json.parse(Routes.utf8(connection.inputStream.use { it.readBytes() })))
                } finally {
                    connection.disconnect()
                }
            } catch (e: Exception) {
                null
            }
        } ?: return
        app.install(manifest)
    }
}
