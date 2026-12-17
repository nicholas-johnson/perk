package dev.perk.ui

import android.Manifest.permission.POST_NOTIFICATIONS
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.platform.LocalContext
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import dev.perk.core.AppConfig
import dev.perk.core.AppModel
import dev.perk.core.Client
import dev.perk.core.Json
import java.security.MessageDigest
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking

private const val CHANNEL = "perk.messages"
private val Context.pushSettings get() = getSharedPreferences("perk.push", Context.MODE_PRIVATE)
private val Context.manager get() = requireNotNull(getSystemService(NotificationManager::class.java))
private fun Context.enabled() = manager.areNotificationsEnabled() &&
    (Build.VERSION.SDK_INT < 33 || checkSelfPermission(POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED)

private fun owner(client: Client): String {
    val identity = client.server + "\u0000" + client.tokens.token.orEmpty()
    return MessageDigest.getInstance("SHA-256").digest(identity.toByteArray()).joinToString("") { "%02x".format(it) }
}

private fun Context.active(client: Client) = pushSettings.getString("owner", null) == owner(client) && enabled()

/** Firebase auto-initialisation is disabled in the manifest until an explicit user action. */
@Composable
internal fun InstallPush(app: AppModel) {
    val action = app.config.navigation.pushAction ?: return
    val context = LocalContext.current.applicationContext
    val scope = rememberCoroutineScope()
    fun report(event: String, token: String = "") {
        scope.launch { app.client.pushEvent(action, event, token) }
    }
    fun register(granted: Boolean) {
        if (!granted || !context.enabled()) {
            report("denied")
            return
        }
        val firebase = FirebaseMessaging.getInstance()
        context.pushSettings.edit().putString("owner", owner(app.client)).apply()
        firebase.isAutoInitEnabled = true
        firebase.token.addOnCompleteListener { task ->
            if (!context.active(app.client)) return@addOnCompleteListener
            if (task.isSuccessful) report("token", task.result) else report("failed")
        }
    }
    val prompt = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { register(it) }
    DisposableEffect(app) {
        app.requestNotifications = {
            if (Build.VERSION.SDK_INT >= 33 && context.checkSelfPermission(POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                prompt.launch(POST_NOTIFICATIONS)
            } else register(true)
        }
        app.onIdentityChanged = {
            if (context.pushSettings.contains("owner")) {
                context.pushSettings.edit().clear().apply()
                val firebase = FirebaseMessaging.getInstance()
                firebase.isAutoInitEnabled = false
                firebase.deleteToken()
                context.manager.cancelAll()
            }
        }
        onDispose {
            app.requestNotifications = {}
            app.onIdentityChanged = {}
        }
    }
}

/** Firebase invokes these callbacks on a worker thread, including after a cold start. */
class PerkMessagingService : FirebaseMessagingService() {
    private val config by lazy {
        AppConfig.of(Json.parse(assets.open("perk.json").bufferedReader().use { it.readText() }),
            allowDev = applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE != 0)
    }
    private fun client() = Client(
        config.server, config.version, KeystoreTokenStore(applicationContext),
        installation = config.installation(applicationContext.noBackupFilesDir),
    )

    override fun onNewToken(token: String) {
        val action = config.navigation.pushAction ?: return
        val client = client()
        if (active(client)) runBlocking { client.pushEvent(action, "token", token) }
    }

    override fun onMessageReceived(message: RemoteMessage) {
        if (!active(client())) return
        val url = message.data["url"] ?: return
        if (config.navigation.classify(url) != "link") return
        val title = message.notification?.title ?: message.data["title"] ?: return
        val intent = Intent(this, PerkActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            .putExtra("url", url)
        val id = (message.messageId ?: url).hashCode()
        val tap = PendingIntent.getActivity(this, id, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        manager.createNotificationChannel(NotificationChannel(CHANNEL, "Messages", NotificationManager.IMPORTANCE_DEFAULT))
        val notification = Notification.Builder(this, CHANNEL)
            .setSmallIcon(applicationInfo.icon.takeIf { it != 0 } ?: android.R.drawable.ic_dialog_info)
            .setContentTitle(title)
            .setContentText(message.notification?.body ?: message.data["body"])
            .setAutoCancel(true)
            .setContentIntent(tap)
            .build()
        manager.notify(id, notification)
    }
}
