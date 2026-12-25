package dev.perk.ui

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.util.LruCache
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.unit.dp
import dev.perk.core.PreferenceStore
import dev.perk.core.PreferenceValue
import dev.perk.core.TokenStore
import java.net.HttpURLConnection
import java.net.URL
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * The session token, encrypted with a key that the Android Keystore holds
 * and never hands out. The encrypted token sits in the app's private
 * preferences. The app turns backups off, so neither leaves this device.
 */
internal class KeystoreTokenStore(context: Context) : TokenStore {
    private val prefs = context.getSharedPreferences("perk", Context.MODE_PRIVATE)
    @Volatile private var cached: String? = null
    private var loaded = false

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply { init(spec) }.generateKey()
    }

    override var token: String?
        get() {
            if (loaded) return cached
            loaded = true
            cached = try {
                prefs.getString(NAME, null)?.let { stored ->
                    val bytes = Base64.decode(stored, Base64.NO_WRAP)
                    // The nonce GCM chose comes first, and is 12 bytes long.
                    val cipher = Cipher.getInstance(TRANSFORMATION)
                    cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, bytes, 0, 12))
                    String(cipher.doFinal(bytes, 12, bytes.size - 12), Charsets.UTF_8)
                }
            } catch (e: Exception) {
                // The key is gone, as after a restore to another phone. Nobody is signed in.
                prefs.edit().remove(NAME).apply()
                null
            }
            return cached
        }
        set(value) {
            cached = value
            loaded = true
            if (value.isNullOrEmpty()) {
                prefs.edit().remove(NAME).apply()
                return
            }
            try {
                val cipher = Cipher.getInstance(TRANSFORMATION)
                cipher.init(Cipher.ENCRYPT_MODE, key())
                val bytes = cipher.iv + cipher.doFinal(value.toByteArray(Charsets.UTF_8))
                prefs.edit().putString(NAME, Base64.encodeToString(bytes, Base64.NO_WRAP)).apply()
            } catch (e: Exception) {
                // The token cannot be kept safely, so it is not kept. The
                // user stays signed in until the app closes.
                prefs.edit().remove(NAME).apply()
            }
        }

    private companion object {
        const val ALIAS = "perk.session"
        const val NAME = "token"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
    }
}

/** Private to this installation. Only opt-in retries retain a write identifier. */
internal class LocalPreferences(context: Context) : PreferenceStore {
    private val prefs = context.getSharedPreferences("perk.values", Context.MODE_PRIVATE)

    override fun read(key: String): PreferenceValue? {
        val value = prefs.getString(key, null) ?: return null
        return PreferenceValue(value, prefs.getString("$key.id", null), prefs.getString("$key.action", null), prefs.getBoolean("$key.manual", false))
    }

    override fun write(key: String, value: PreferenceValue) {
        prefs.edit().putString(key, value.value)
            .putString("$key.id", value.pending)
            .putString("$key.action", value.action)
            .putBoolean("$key.manual", value.manualOnly)
            .apply()
    }
}

/** Loads the pictures `<Image>` shows, and keeps the recent ones in memory. */
internal object Images {
    private val cache = object : LruCache<String, Bitmap>(24 * 1024 * 1024) {
        override fun sizeOf(key: String, value: Bitmap): Int = value.byteCount
    }

    /** The longest side a picture is decoded at. A larger one is scaled down. */
    private const val LONGEST = 2048

    /** The most bytes read for one picture. */
    private const val LARGEST = 16 * 1024 * 1024

    fun decode(bytes: ByteArray): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        var sample = 1
        while (maxOf(bounds.outWidth, bounds.outHeight) / sample > LONGEST) sample *= 2
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample })
    }

    suspend fun load(url: String): Bitmap? {
        cache.get(url)?.let { return it }
        val bitmap = withContext(Dispatchers.IO) {
            try {
                val connection = URL(url).openConnection() as HttpURLConnection
                connection.connectTimeout = 15_000
                connection.readTimeout = 30_000
                try {
                    if (connection.responseCode != 200) return@withContext null
                    val bytes = connection.inputStream.use { stream ->
                        val out = java.io.ByteArrayOutputStream()
                        val buffer = ByteArray(16 * 1024)
                        while (true) {
                            val n = stream.read(buffer)
                            if (n < 0) break
                            out.write(buffer, 0, n)
                            if (out.size() > LARGEST) return@withContext null
                        }
                        out.toByteArray()
                    }
                    decode(bytes)
                } finally {
                    connection.disconnect()
                }
            } catch (e: Exception) {
                null
            }
        }
        if (bitmap != null) cache.put(url, bitmap)
        return bitmap
    }
}

/**
 * The arrow in the top bar that goes back. It is drawn here so the app does
 * not carry Material's whole icon set for one arrow. It points the other
 * way in a right-to-left language.
 */
internal val BackArrow: ImageVector = ImageVector.Builder(name = "Back", defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f, autoMirror = true).apply {
    path(fill = SolidColor(Color.Black)) {
        moveTo(20f, 11f)
        horizontalLineTo(7.83f)
        lineToRelative(5.59f, -5.59f)
        lineTo(12f, 4f)
        lineToRelative(-8f, 8f)
        lineToRelative(8f, 8f)
        lineToRelative(1.41f, -1.41f)
        lineTo(7.83f, 13f)
        horizontalLineTo(20f)
        verticalLineToRelative(-2f)
        close()
    }
}.build()
