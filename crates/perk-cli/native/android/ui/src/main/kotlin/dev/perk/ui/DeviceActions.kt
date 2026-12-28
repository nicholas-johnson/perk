package dev.perk.ui

import android.app.*
import android.content.Context
import android.content.BroadcastReceiver
import android.os.Build
import android.net.Uri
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

    private var biometrics: CancellationSignal? = null
    private var generation = 0
    fun dispose() {
        pending?.complete(false)
        pending = null
        biometrics?.cancel()
        biometrics = null
        generation++
    }

    fun reset() {
        dispose()
        activity.stopService(Intent(activity, PerkSessionService::class.java))
        PerkSessionService.latest = outcome("stopped")
    }

    private suspend fun biometric(): Json {
        if (Build.VERSION.SDK_INT < 28 || biometrics != null) return outcome("unavailable")
        val reply = CompletableDeferred<Json>()
        val signal = CancellationSignal()
        biometrics = signal
        val executor = ContextCompat.getMainExecutor(activity)
        try {
            val prompt = android.hardware.biometrics.BiometricPrompt.Builder(activity)
                .setTitle("Verify your identity")
                .setNegativeButton("Cancel",executor) { _,_ -> reply.complete(outcome("cancelled")) }
                .build()
            prompt.authenticate(signal,executor,object : android.hardware.biometrics.BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: android.hardware.biometrics.BiometricPrompt.AuthenticationResult) {
                    reply.complete(outcome(if (biometrics === signal) "success" else "cancelled"))
                }
                override fun onAuthenticationError(code: Int, message: CharSequence) {
                    reply.complete(outcome(when(code){5,10,13 -> "cancelled"; 7,9 -> "denied"; else -> "unavailable"}))
                }
            })
            return reply.await()
        } finally { if (biometrics === signal) biometrics = null; signal.cancel() }
    }

    private suspend fun reminder(input:Json,cancel:Boolean):Json {
        val id = (if (cancel) input.string else input["id"]?.string)?.takeIf {it.isNotBlank()} ?: return outcome("invalid")
        val notification = Intent(activity,ReminderReceiver::class.java)
            .setData(Uri.fromParts("perk-reminder",id,null))
            .putExtra("id",id).putExtra("route",input["route"]?.string ?: "/")
            .putExtra("title",input["title"]?.string).putExtra("body",input["body"]?.string)
        val alarms = activity.getSystemService(AlarmManager::class.java) ?: return outcome("unavailable")
        val notifications = activity.getSystemService(NotificationManager::class.java) ?: return outcome("unavailable")
        val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        if (cancel) {
            alarms.cancel(PendingIntent.getBroadcast(activity,0,notification,flags))
            notifications.cancel(id,23)
            return outcome("success")
        }
        val seconds = input["seconds"]?.number ?: return outcome("invalid")
        if (seconds < 1 || input["title"]?.string.isNullOrEmpty()) return outcome("invalid")
        if (Build.VERSION.SDK_INT >= 33 && activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            if (pending != null) return outcome("unavailable")
            val result = CompletableDeferred<Boolean>()
            pending = result
            permission.launch(Manifest.permission.POST_NOTIFICATIONS)
            if (!result.await()) return outcome("denied")
        }
        if (!notifications.areNotificationsEnabled()) return outcome("denied")
        alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP,System.currentTimeMillis()+(seconds*1000).toLong(),
            PendingIntent.getBroadcast(activity,0,notification,flags))
        return outcome("success")
    }

    suspend fun run(name: String, args: List<Json>): Json {
        if (activity.isFinishing || activity.isDestroyed) return outcome("cancelled")
        val input = args.firstOrNull()
        return try {
            when (name) {
                "directions" -> {
                    val lat = input?.get("latitude")?.number ?: return outcome("invalid")
                    val lon = input["longitude"]?.number ?: return outcome("invalid")
                    if (kotlin.math.abs(lat)>90 || kotlin.math.abs(lon)>180) return outcome("invalid")
                    activity.startActivity(Intent(Intent.ACTION_VIEW,Uri.parse("geo:$lat,$lon?q=$lat,$lon")))
                    outcome("presented")
                }
                "biometric" -> biometric()
                "notify","cancelNotification" -> reminder(input ?: return outcome("invalid"),name=="cancelNotification")
                "locationStatus" -> PerkSessionService.latest
                "audioControl" -> PerkSessionService.control(input?.get("action")?.string)
                "stopLocation" -> PerkSessionService.stopTracking()
                "startLocation","playAudio" -> {
                    val epoch = generation
                    val service = Intent(activity,PerkSessionService::class.java).setAction(name)
                    if (name=="startLocation") {
                        val reading = location()
                        if (epoch!=generation) return outcome("cancelled")
                        if (reading["status"]?.string!="success") return reading
                        service.putExtra("distance",(input?.get("distance")?.number ?: 25.0).coerceAtLeast(5.0))
                        PerkSessionService.latest = reading
                    } else {
                        val src = input?.get("src")?.string ?: return outcome("invalid")
                        if (Uri.parse(src).scheme!="https" || Uri.parse(src).host.isNullOrBlank()) return outcome("invalid")
                        service.putExtra("src",src)
                    }
                    activity.startForegroundService(service)
                    outcome("started")
                }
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
                    val start = calendarMillis(input["start"]) ?: return outcome("invalid")
                    val end = calendarMillis(input["end"])
                        ?: input["minutes"]?.number?.takeIf { it > 0 }?.let { start + (it * 60_000).toLong() }
                        ?: return outcome("invalid")
                    if (end <= start) return outcome("invalid")
                    val url = input["url"]?.string
                    val notes = listOfNotNull(input["notes"]?.string, url).joinToString("\n")
                    val insert = Intent(Intent.ACTION_INSERT, CalendarContract.Events.CONTENT_URI)
                        .putExtra(CalendarContract.Events.TITLE, title)
                        .putExtra(CalendarContract.EXTRA_EVENT_BEGIN_TIME, start)
                        .putExtra(CalendarContract.EXTRA_EVENT_END_TIME, end)
                    if (notes.isNotEmpty()) insert.putExtra(CalendarContract.Events.DESCRIPTION, notes)
                    try {
                        activity.startActivity(insert)
                        outcome("presented")
                    } catch (_: android.content.ActivityNotFoundException) {
                        val alarm = input["alarm"]?.number?.toInt() ?: 0
                        val stamp = java.time.format.DateTimeFormatter.ofPattern("uuuuMMdd'T'HHmmss'Z'", java.util.Locale.ROOT).withZone(java.time.ZoneOffset.UTC)
                        val ics = buildString {
                            append("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\n")
                            append("DTSTART:").append(stamp.format(java.time.Instant.ofEpochMilli(start))).append("\r\n")
                            append("DTEND:").append(stamp.format(java.time.Instant.ofEpochMilli(end))).append("\r\n")
                            append("SUMMARY:").append(title.replace("\n", " ")).append("\r\n")
                            if (!url.isNullOrEmpty()) append("URL:").append(url).append("\r\n")
                            if (notes.isNotEmpty()) append("DESCRIPTION:").append(notes.replace("\n", "\\n")).append("\r\n")
                            if (alarm > 0) append("BEGIN:VALARM\r\nTRIGGER:-PT").append(alarm).append("M\r\nACTION:DISPLAY\r\nDESCRIPTION:").append(title.replace("\n", " ")).append("\r\nEND:VALARM\r\n")
                            append("END:VEVENT\r\nEND:VCALENDAR\r\n")
                        }
                        val share = Intent(Intent.ACTION_SEND).setType("text/calendar").putExtra(Intent.EXTRA_TEXT, ics)
                        activity.startActivity(Intent.createChooser(share, title))
                        outcome("exported")
                    }
                }
                "haptic" -> outcome(if (activity.window.decorView.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)) "success" else "unavailable")
                "location" -> location()
                else -> outcome("unavailable")
            }
        } catch (_: SecurityException) { outcome("denied") }
          catch (_: IllegalStateException) { outcome("unavailable") }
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

class ReminderReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        val id = intent.getStringExtra("id") ?: return
        val open = Intent(context,PerkActivity::class.java).setAction("dev.perk.REMINDER")
            .setData(intent.data).putExtra("route",intent.getStringExtra("route"))
        manager.createNotificationChannel(NotificationChannel("reminders","Reminders",NotificationManager.IMPORTANCE_DEFAULT))
        val notice = Notification.Builder(context,"reminders").setSmallIcon(android.R.drawable.ic_dialog_info)
            .setContentTitle(intent.getStringExtra("title")).setContentText(intent.getStringExtra("body"))
            .setContentIntent(PendingIntent.getActivity(context,0,open,PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
            .setAutoCancel(true).build()
        if (manager.areNotificationsEnabled()) manager.notify(id,23,notice)
    }
}

/** A running service belongs to the app and survives an activity recreation. */
class PerkSessionService : Service(), android.location.LocationListener {
    private var player: android.media.MediaPlayer? = null
    private var tracking = false
    private var prepared = false
    private var status = "stopped"
    private val location get() = requireNotNull(getSystemService(LocationManager::class.java))
    override fun onBind(intent:Intent?) = null

    override fun onLocationChanged(p:android.location.Location) {
        if (tracking) latest = outcome("success", Json.Obj(mapOf("latitude" to Json.Num(p.latitude),
            "longitude" to Json.Num(p.longitude),"accuracy" to Json.Num(p.accuracy.toDouble()))))
    }
    override fun onProviderDisabled(provider:String) { latest = outcome("unavailable") }
    override fun onProviderEnabled(provider:String) {}
    @Deprecated("Legacy Android")
    override fun onStatusChanged(provider:String?,status:Int,extras:android.os.Bundle?) {}

    private fun update() {
        if (!tracking && player==null) { stopForeground(STOP_FOREGROUND_REMOVE); stopSelf(); return }
        val notifications = requireNotNull(getSystemService(NotificationManager::class.java))
        notifications.createNotificationChannel(NotificationChannel("active","Ongoing activities",NotificationManager.IMPORTANCE_LOW))
        val stop = PendingIntent.getService(this,0,Intent(this,PerkSessionService::class.java).setAction("stop"),PendingIntent.FLAG_IMMUTABLE)
        val label = if (tracking && player!=null) "Location and audio active" else if (tracking) "Location active" else "Audio active"
        val notice = Notification.Builder(this,"active").setSmallIcon(android.R.drawable.ic_media_play)
            .setContentTitle(label).setOngoing(true).addAction(android.R.drawable.ic_media_pause,"Stop",stop).build()
        if (Build.VERSION.SDK_INT >= 29) {
            val flags = (if (tracking) android.content.pm.ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION else 0) or
                (if (player!=null) android.content.pm.ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK else 0)
            startForeground(47,notice,flags)
        } else startForeground(47,notice)
    }
    @android.annotation.SuppressLint("MissingPermission")
    override fun onStartCommand(intent:Intent?,flags:Int,startId:Int):Int {
        active = this
        try {
            when (intent?.action) {
                "playAudio" -> {
                    player?.release()
                    prepared = false
                    status = "loading"
                    val p = android.media.MediaPlayer()
                    player = p
                    update()
                    p.setAudioAttributes(android.media.AudioAttributes.Builder().setUsage(android.media.AudioAttributes.USAGE_MEDIA).build())
                    p.setDataSource(requireNotNull(intent.getStringExtra("src")))
                    p.setOnPreparedListener { if (player === it) {prepared=true;it.start();status="playing"} }
                    p.setOnCompletionListener { if (player === it) control("stop") }
                    p.setOnErrorListener { item,_,_ -> if (player === item) {control("stop");status="failed"};true }
                    p.prepareAsync()
                }
                "startLocation" -> {
                    tracking=true
                    update()
                    location.requestLocationUpdates(LocationManager.NETWORK_PROVIDER,5000L,
                        intent.getDoubleExtra("distance",25.0).toFloat(),this)
                }
                else -> stopSelf()
            }
        } catch (_:Exception) { stopSelf() }
        return START_NOT_STICKY
    }
    override fun onDestroy() {
        if (tracking) location.removeUpdates(this)
        player?.release()
        if (active===this) {active=null;latest=outcome("stopped")}
        super.onDestroy()
    }
    companion object {
        private var active: PerkSessionService? = null
        var latest = outcome("stopped")
        fun stopTracking():Json {
            active?.run { if (tracking) location.removeUpdates(this);tracking=false;update() }
            latest = outcome("stopped")
            return latest
        }
        fun control(action:String?):Json {
            val service = active ?: return outcome("stopped")
            with(service) {
                val p = player ?: return outcome(status)
                when(action) {
                    "stop" -> {p.release();player=null;status="stopped";prepared=false;update()}
                    "pause" -> if (prepared) {p.pause();status="paused"}
                    "resume" -> if (prepared) {p.start();status="playing"}
                    "status" -> Unit
                    else -> return outcome("invalid")
                }
                return outcome(status)
            }
        }
    }
}

private fun calendarMillis(value: dev.perk.core.Json?): Long? {
    value?.number?.takeIf { it.isFinite() }?.let { return it.toLong() }
    val text = value?.string?.takeIf { it.isNotEmpty() } ?: return null
    return runCatching { java.time.Instant.parse(text).toEpochMilli() }.getOrNull()
        ?: runCatching { java.time.OffsetDateTime.parse(text).toInstant().toEpochMilli() }.getOrNull()
}

class PerkTransferService : Service() {
    override fun onBind(intent: Intent?) = null
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(NotificationChannel("uploads", "Uploads", NotificationManager.IMPORTANCE_LOW))
        startForeground(4279, Notification.Builder(this, "uploads")
            .setSmallIcon(android.R.drawable.stat_sys_upload)
            .setContentTitle("Uploading attachments").setOngoing(true).build())
        return START_NOT_STICKY
    }
    override fun onTimeout(startId:Int, fgsType:Int) { stopSelf() }
}
