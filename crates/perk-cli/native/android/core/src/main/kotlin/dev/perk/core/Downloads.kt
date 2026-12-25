package dev.perk.core

import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** Private, foreground text transfers. The local identity never appears in a file name or sidecar. */
internal class Downloads(private val root: File, private val client: Client) {
    private val locks = Array(16) { Mutex() }
    private fun owner(token: String) = File(root, hash(client.server + "\u0000" + token))
    fun revoke(token: String) { owner(token).deleteRecursively() }

    fun file(src: String, max: Long): Transfer? {
        val token = client.tokens.token?.takeIf { it.isNotBlank() } ?: return null
        if (!client.localAction(src) || src.contains("?") || src.contains("%") || src.split("/").any { it=="." || it==".." } || max !in 1L..268435456L) return null
        val host = client.linkHost
        val epoch = client.generation
        val key = hash((client.profile?.let { "$it\u0000" } ?: "") + host.orEmpty() + "\u0000" + src)
        val dir = File(owner(token), key)
        val headers = client.headers().apply {
            put("Accept", "text/plain, application/octet-stream")
            put("Accept-Encoding", "identity")
        }
        return Transfer(dir, client.url(src), headers, max, locks[key.first().digitToInt(16)]) {
            client.generation == epoch && client.tokens.token == token && host == client.linkHost
        }
    }

    private fun hash(value: String) = MessageDigest.getInstance("SHA-256")
        .digest(value.toByteArray()).joinToString("") { "%02x".format(it) }
}

internal class Transfer(
    private val dir: File, private val url: String, private val headers: Map<String, String>,
    private val max: Long, private val lock: Mutex, val current: () -> Boolean,
) {
    data class State(val status: String, val fraction: Double)
    private val body = File(dir, "body")
    private val part = File(dir, "partial")
    private val meta = File(dir, "validator")
    private val active = AtomicReference<HttpURLConnection?>()

    fun interrupt() { active.getAndSet(null)?.disconnect() }
    private fun authorize() { check(current()) }
    suspend fun delete() = lock.withLock { authorize(); check(dir.deleteRecursively()) }
    suspend fun imageData(): ByteArray? = lock.withLock {
        authorize()
        if (body.length() !in 1..minOf(max,16777216L)) return@withLock null
        body.readBytes().also {authorize()}
    }
    suspend fun preview() = lock.withLock {
        authorize()
        check(body.length() in 1..max)
        val bytes = ByteArray(minOf(body.length(), 1048576L).toInt())
        body.inputStream().use { java.io.DataInputStream(it).readFully(bytes) }
        authorize()
        bytes.decodeToString() + if (body.length() > bytes.size) "\n… (preview)" else ""
    }

    private fun checkpoint(): Pair<String, Long>? {
        if (!part.isFile || !meta.isFile) return null
        val lines = meta.readLines()
        val total = lines.getOrNull(1)?.toLongOrNull() ?: return null
        return if (total in 1..max && part.length() in 1 until total && strong(lines[0]))
            lines[0] to total else null
    }
    private fun strong(s: String) = s.length in 2..512 && s.first() == '"' && s.last() == '"' &&
        s.substring(1, s.lastIndex).all { it.code in 33..126 && it != '"' }

    suspend fun state() = lock.withLock {
        authorize()
        val saved = checkpoint()
        when {
            body.length() in 1..max -> State("ready", 1.0)
            saved != null -> State("paused", part.length().toDouble() / saved.second)
            else -> State("idle", 0.0)
        }
    }

    /** Range fallback 200 always truncates. A changed or invalid 206 can never append. */
    suspend fun fetch(progress: suspend (Double) -> Unit) = lock.withLock {
        authorize()
        check(dir.isDirectory || dir.mkdirs())
        while (true) {
            currentCoroutineContext().ensureActive()
            authorize()
            val saved = checkpoint()
            val start = if (saved == null) 0L else part.length()
            val end = minOf(start + 1048575, (saved?.second ?: max) - 1)
            val http = URL(url).openConnection() as HttpURLConnection
            active.set(http)
            try {
                http.instanceFollowRedirects = false
                http.useCaches = false
                http.connectTimeout = 15000
                http.readTimeout = 30000
                headers.forEach { (name, value) -> http.setRequestProperty(name, value) }
                http.setRequestProperty("Range", "bytes=$start-$end")
                if (saved != null) http.setRequestProperty("If-Range", saved.first)
                val code = http.responseCode
                if (code != 200 && code != 206) {
                    if (code in listOf(401, 403, 416)) dir.deleteRecursively()
                    throw IOException("Download unavailable")
                }
                check(http.contentEncoding?.equals("identity", true) != false)
                val type = http.contentType.orEmpty().lowercase().replace(" ", "")
                check(type in setOf("application/octet-stream", "text/plain", "text/plain;charset=utf-8", "text/plain;charset=\"utf-8\""))
                val length = http.getHeaderField("Content-Length")?.toLongOrNull()
                check(length != null && length in 1..max)
                val etag = http.getHeaderField("ETag").orEmpty()
                check(strong(etag))
                val append = code == 206 && start > 0
                val total = if (code == 206) {
                    val range = http.getHeaderField("Content-Range").orEmpty()
                    val size = range.substringAfterLast('/').toLong()
                    val last = start + length - 1
                    check(size in 1..max && last <= end && last < size && range == "bytes $start-$last/$size")
                    if (saved != null && saved != (etag to size)) {
                        check(dir.deleteRecursively())
                        throw IOException("Version changed")
                    }
                    size
                } else length
                authorize()
                if (!append) {
                    if (part.exists()) check(part.delete())
                    meta.writeText("$etag\n$total")
                }
                var left: Long = length
                http.inputStream.use { stream ->
                    java.io.FileOutputStream(part, append).use { output ->
                        val bytes = ByteArray(65536)
                        while (left > 0) {
                            currentCoroutineContext().ensureActive()
                            val count = stream.read(bytes, 0, minOf(bytes.size.toLong(), left).toInt())
                            if (count <= 0) throw IOException("Interrupted")
                            authorize()
                            output.write(bytes, 0, count)
                            left -= count
                        }
                        output.fd.sync()
                    }
                }
                currentCoroutineContext().ensureActive()
                authorize()
                val size = part.length()
                if (size == total) {
                    check(part.renameTo(body))
                    meta.delete()
                    break
                }
                check(code == 206 && size > start)
                progress(size.toDouble() / total)
            } finally {
                active.compareAndSet(http, null)
                http.disconnect()
            }
        }
    }
}
