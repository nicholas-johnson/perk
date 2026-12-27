package dev.perk.core

import java.net.HttpURLConnection
import java.net.URL
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/**
 * Where the session token is kept between launches. On a phone this is a
 * file encrypted with a key from the Android Keystore.
 */
interface TokenStore {
    var token: String?
}

/** A token that lasts as long as the process. Tests use it. */
class MemoryTokenStore(override var token: String? = null) : TokenStore

class HttpRequest(val method: String, val url: String, val headers: Map<String, String>, val body: ByteArray?)

class HttpResponse(val status: Int, val body: ByteArray)

/**
 * Sends one request and waits for the answer. The app uses
 * `HttpURLConnection`; tests answer from memory.
 */
fun interface Transport {
    fun send(request: HttpRequest): HttpResponse
}

/**
 * `HttpURLConnection`, without cookies. The session is the bearer token and
 * nothing else, so two requests can never disagree about who is signed in.
 */
class UrlTransport : Transport {
    override fun send(request: HttpRequest): HttpResponse {
        val connection = URL(request.url).openConnection() as HttpURLConnection
        try {
            connection.requestMethod = request.method
            connection.connectTimeout = 15_000
            connection.readTimeout = 30_000
            connection.instanceFollowRedirects = false
            connection.useCaches = false
            for ((name, value) in request.headers) connection.setRequestProperty(name, value)
            if (request.body != null) {
                connection.doOutput = true
                connection.setFixedLengthStreamingMode(request.body.size)
                connection.outputStream.use { it.write(request.body) }
            }
            val status = connection.responseCode
            val stream = if (status in 200..299) connection.inputStream else connection.errorStream
            return HttpResponse(status, stream?.use { it.readBytes() } ?: ByteArray(0))
        } finally {
            connection.disconnect()
        }
    }
}

/** Why a request did not give the app what it asked for. */
sealed class Failure {
    /**
     * `401`: nobody is signed in, or the session ended. The app opens the
     * login screen.
     */
    object Unauthorized : Failure()

    /** `404`: the server has nothing at this path. */
    object NotFound : Failure()

    /** `426`: this build is older than the server's `[native] min_version`. */
    data class UpdateRequired(val message: String) : Failure()

    /** Anything else, with text that is safe to show. */
    data class Message(val message: String) : Failure()

    /** The failure as a sentence to show. */
    val text: String
        get() = when (this) {
            Unauthorized -> "Please sign in."
            NotFound -> "Not found."
            is UpdateRequired -> message
            is Message -> message
        }
}

/** What a request came back with. */
sealed class Answer<out T> {
    data class Ok<T>(val value: T) : Answer<T>()

    data class Failed(val failure: Failure) : Answer<Nothing>()
}

/** What a successful post answers with: where to go next, as an `href`. */
data class PostResult(val redirect: String?)

/** Talks to the Perk server: a screen's data, and its actions. */
class Client(
    server: String,
    /** The app's version, sent as `Perk-App-Version`. */
    val version: String,
    val tokens: TokenStore,
    private val transport: Transport = UrlTransport(),
    /** Where a request waits for its answer. */
    private val io: CoroutineContext = Dispatchers.IO,
    private val installation: java.util.UUID? = null,
) {
    /** `https://example.com`, with no trailing slash. */
    val server: String = server.trimEnd('/')
    // Routing hint only. The transport origin always remains the configured server.
    internal var generation = 0L
        private set
    internal var linkHost: String? = null
        set(value) { if (field != value) generation++; field = value }
    var profile: String? = null
        internal set(value) { if (field != value) generation++; field = value }

    /**
     * A path on the server as a full URL. A URL that is already full is
     * returned as it is, and `//host/path` gets `https:`.
     */
    fun url(href: String): String = when {
        href.startsWith("//") -> "https:$href"
        href.startsWith("/") -> server + href
        else -> href
    }

    /** Only an absolute path on the configured origin may carry a bearer token. */
    internal fun localAction(action: String): Boolean {
        if (!action.startsWith('/') || action.startsWith("//") || '\\' in action) return false
        val uri = runCatching { java.net.URI(action) }.getOrNull() ?: return false
        if (uri.isAbsolute || uri.rawAuthority != null || uri.rawFragment != null) return false
        val path = uri.path ?: return false
        return !path.startsWith("//") && '\\' !in path && path.none { it.isISOControl() } &&
            path.split('/').none { it == "." || it == ".." }
    }

    internal fun headers(): MutableMap<String, String> {
        val h = linkedMapOf("Perk-Client" to "native", "Perk-App-Version" to version, "Accept" to "application/json")
        profile?.let { h["Perk-Expected-Profile"] = it }
        linkHost?.let { h["Perk-Link-Host"] = it }
        installation?.let { h["Perk-Installation"] = it.toString() }
        val token = tokens.token
        if (!token.isNullOrEmpty()) h["Authorization"] = "Bearer $token"
        return h
    }

    private suspend fun send(request: HttpRequest, structured: Boolean = false): Answer<Json> {
        val epoch = generation
        val response = try {
            withContext(io) { transport.send(request) }
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            return Answer.Failed(Failure.Message("The server could not be reached. Check your connection and try again."))
        }
        if (epoch != generation || request.headers["Perk-Link-Host"] != linkHost || request.headers["Authorization"] != headers()["Authorization"]) {
            return Answer.Failed(Failure.Message("The session changed."))
        }
        val body = try {
            Json.parse(Routes.utf8(response.body))
        } catch (e: Json.ParseError) {
            null
        }
        if (structured && response.status != 401 && response.status != 426) {
            val result = body?.obj.orEmpty()
            val status = when (response.status) {
                202 -> "pending"
                in 200..299 -> result["status"]?.string?.takeIf {
                    it in setOf("success", "pending", "invalid", "conflict", "failed", "unknown")
                } ?: "unknown"
                403 -> "denied"
                409 -> "conflict"
                400, 422 -> if ("errors" in result) "invalid" else "failed"
                408, in 500..599 -> "unknown"
                else -> "failed"
            }
            return Answer.Ok(Json.Obj(result + ("status" to Json.Str(status))))
        }
        if (response.status in 200..299) {
            return if (body != null) Answer.Ok(body) else Answer.Failed(Failure.Message("The server sent an answer this app could not read."))
        }
        val said = body?.get("error")?.string
        return Answer.Failed(
            when (response.status) {
                401 -> {
                    // The token, if there was one, no longer names a session.
                    profile = null
                    tokens.token = null
                    Failure.Unauthorized
                }
                404 -> Failure.NotFound
                426 -> Failure.UpdateRequired(said ?: "This version of the app is no longer supported. Update it to continue.")
                else -> {
                    // A form that failed validation lists a message for each field.
                    val errors = body?.get("errors")?.obj
                    if (!errors.isNullOrEmpty()) {
                        Failure.Message(errors.keys.sorted().mapNotNull { errors[it]?.string }.joinToString("\n"))
                    } else {
                        Failure.Message(said ?: "The server answered with an error (${response.status}).")
                    }
                }
            },
        )
    }

    /**
     * Loads a screen's data: every `load="server"` source, or the one
     * source named. The answer maps each source's name to its value.
     */
    suspend fun data(path: String, query: List<Field>, source: SourceRequest? = null): Answer<Map<String, Json>> {
        if (!path.startsWith('/') || path.startsWith("//") || '\\' in path) {
            return Answer.Failed(Failure.Message("Invalid screen destination."))
        }
        val relative = Routes.dataUrl(path, query, source)
        return when (val answer = send(HttpRequest("GET", server + relative, headers(), null))) {
            is Answer.Ok -> Answer.Ok(answer.value["s"]?.obj ?: emptyMap())
            is Answer.Failed -> answer
        }
    }

    /** One attempt only. An unknown outcome needs an application receipt lookup. */
    suspend fun command(path: String, body: Json): Answer<Json> {
        val data = runCatching { body.encoded().toByteArray() }.getOrNull()
        if (!localAction(path) || data == null) return Answer.Ok(Json.Obj(mapOf("status" to Json.Str("failed"))))
        val h = headers()
        h["Content-Type"] = "application/json"
        return send(HttpRequest("POST", server + path, h, data), structured = true)
    }

    /** Posts a staged file as multipart and reads a command-style JSON reply. */
    internal suspend fun uploadCommand(path: String, name: String, file: SelectedFile, fields: List<Field>): Answer<Json> {
        if (!localAction(path) || file.bytes.size > 16 * 1024 * 1024) {
            return Answer.Ok(Json.Obj(mapOf("status" to Json.Str("failed"))))
        }
        val epoch = generation
        val boundary = "perk-" + java.util.UUID.randomUUID()
        val h = headers()
        h["Content-Type"] = "multipart/form-data; boundary=$boundary"
        val body = multipart(fields, name, file, boundary)
        if (generation != epoch || h["Perk-Link-Host"] != linkHost || headers()["Authorization"] != h["Authorization"]) {
            return Answer.Failed(Failure.Message("The session changed."))
        }
        return send(HttpRequest("POST", server + path, h, body), structured = true)
    }

    /** Registration does not follow a redirect or change the app's session. */
    internal suspend fun pushEvent(action: String, event: String, token: String): Boolean {
        if (!localAction(action)) return false
        if (event !in setOf("token", "denied", "failed") || (event == "token") != token.isNotEmpty()) return false
        val h = headers()
        h["Content-Type"] = "application/x-www-form-urlencoded"
        h["Perk-Notification"] = "1"
        val body = Routes.formEncode(listOf(Field("event", event), Field("token", token), Field("platform", "android")))
        val request = HttpRequest("POST", server + action, h, body.toByteArray())
        return try {
            withContext(io) { transport.send(request).status in 200..299 }
        } catch (_: java.io.IOException) {
            false
        }
    }

    /** Pin verification to the session that opened the store sheet. */
    fun purchaseVerifier(action: String): (suspend (ByteArray) -> Boolean)? {
        if (!server.startsWith("https://") || !localAction(action)) return null
        val h = headers()
        if (h["Authorization"] == null) return null
        h["Content-Type"] = "application/json"
        val epoch = generation
        return verify@{ body ->
            if (epoch != generation) return@verify false
            if (h["Perk-Link-Host"] != linkHost || h["Authorization"] != headers()["Authorization"]) return@verify false
            val result = send(HttpRequest("POST", server + action, h, body)) as? Answer.Ok ?: return@verify false
            result.value["granted"]?.bool == true && result.value["redirect"] == null && result.value["token"] == null
        }
    }

    internal enum class SaveResult { SUCCESS, TRANSIENT, FAILED }

    /** Side-effect free for the local session. A save can never sign in or navigate. */
    internal suspend fun savePreference(action: String, key: String, value: String, id: String, profile: String): SaveResult {
        if (!localAction(action)) return SaveResult.FAILED
        val h = headers()
        h["Content-Type"] = "application/x-www-form-urlencoded"
        h["Perk-Save"] = "1"
        val body = Routes.formEncode(listOf(Field("key", key), Field("value", value), Field("write_id", id), Field("scope", profile)))
        val request = HttpRequest("POST", server + action, h, body.toByteArray())
        return try {
            val response = withContext(io) { transport.send(request) }
            if (response.status >= 500 || response.status == 408 || response.status == 429) return SaveResult.TRANSIENT
            if (response.status !in 200..299) return SaveResult.FAILED
            val result = Json.parse(Routes.utf8(response.body))
            if (result["type"]?.string == "success" && result["token"] == null && result["redirect"] == null) {
                SaveResult.SUCCESS
            } else SaveResult.FAILED
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (_: Json.ParseError) {
            SaveResult.FAILED
        } catch (_: Exception) {
            SaveResult.TRANSIENT
        }
    }

    /**
     * Posts a `<Button action>`. The token the server answers with replaces
     * the stored one: signing in sets it, signing out clears it.
     */
    suspend fun post(action: String, fields: List<Field>): Answer<PostResult> {
        if (!localAction(action)) return Answer.Failed(Failure.Message("Invalid action destination."))
        val h = headers()
        h["Content-Type"] = "application/x-www-form-urlencoded"
        val body = Routes.formEncode(fields).toByteArray(Charsets.UTF_8)
        return submit(HttpRequest("POST", server + action, h, body))
    }

    internal suspend fun upload(action: String, fields: List<Field>, name: String, file: SelectedFile): Answer<PostResult> {
        if (!localAction(action) || file.bytes.size > 16 * 1024 * 1024) {
            return Answer.Failed(Failure.Message("Invalid upload destination or file size."))
        }
        val epoch = generation
        val boundary = "perk-" + java.util.UUID.randomUUID()
        val h = headers()
        h["Content-Type"] = "multipart/form-data; boundary=$boundary"
        val body = multipart(fields, name, file, boundary)
        if (generation != epoch || h["Perk-Link-Host"] != linkHost || headers()["Authorization"] != h["Authorization"]) return Answer.Failed(Failure.Message("The session changed."))
        return submit(HttpRequest("POST", server + action, h, body))
    }

    private suspend fun multipart(fields: List<Field>, name: String, file: SelectedFile, boundary: String): ByteArray =
        withContext(io) {
            val out = java.io.ByteArrayOutputStream()
            fun line(text: String) = out.write((text + "\r\n").toByteArray())
            fun clean(text: String) = text.map { if (it.code < 32 || it in "\"\\/") '_' else it }.joinToString("")
            for (field in fields) {
                line("--$boundary")
                line("Content-Disposition: form-data; name=\"${clean(field.name)}\"")
                line("")
                line(field.value)
            }
            val filename = clean(file.filename.take(255)).ifBlank { "upload" }
            val mime = file.contentType.takeIf { it.matches(Regex("[a-zA-Z0-9.+_-]+/[a-zA-Z0-9.+_-]+")) }
                ?: "application/octet-stream"
            line("--$boundary")
            line("Content-Disposition: form-data; name=\"${clean(name)}\"; filename=\"$filename\"")
            line("Content-Type: $mime")
            line("")
            out.write(file.bytes)
            line("")
            line("--$boundary--")
            out.toByteArray()
        }

    private suspend fun submit(request: HttpRequest): Answer<PostResult> {
        return when (val answer = send(request)) {
            is Answer.Ok -> {
                val token = answer.value["token"]
                if (token != null) {
                    if (tokens.token != token.string) profile = null
                    tokens.token = token.string
                }
                Answer.Ok(PostResult(answer.value["redirect"]?.string))
            }
            is Answer.Failed -> answer
        }
    }
}

internal class SelectedFile(val filename: String, val contentType: String, val bytes: ByteArray)
internal class StagedFile(val name: String, val file: SelectedFile, val token: String?, val profile: String?) {
    val bytes get() = file.bytes
}

/** Keep a failed selection in memory only until a successful submit or a new selection. */
internal class UploadState(private val maxBytes: Int) {
    var file: SelectedFile? = null
        private set
    var status = ""
        private set

    fun cancel() { status = "cancelled" }
    fun tooLarge() {
        file = null
        status = "tooLarge"
    }
    fun pick(next: SelectedFile) {
        if (next.bytes.size > maxBytes) return tooLarge()
        file = next
        status = "uploading"
    }
    fun retry() {
        if (file != null) status = "uploading"
    }
    fun finish(success: Boolean) {
        if (success) file = null
        status = if (success) "uploaded" else "failed"
    }
}

/** Read at most the limit plus a sentinel byte, even when a provider reports no length. */
internal fun readSelection(input: java.io.InputStream, maxBytes: Int): ByteArray? {
    require(maxBytes in 1..16 * 1024 * 1024)
    val out = java.io.ByteArrayOutputStream()
    val chunk = ByteArray(8192)
    while (true) {
        val n = input.read(chunk, 0, minOf(chunk.size, maxBytes - out.size() + 1))
        if (n < 0) return out.toByteArray()
        if (n == 0) throw java.io.IOException("No data returned")
        if (n + out.size() > maxBytes) return null
        out.write(chunk, 0, n)
    }
}

/** The provider is opened on the IO dispatcher. Never trust the provider's size alone. */
internal class StreamingFile(val name: String, val mime: String, val size: Long?, val open: () -> java.io.InputStream)

internal suspend fun Client.streamUpload(
    widget: ResolvedNode.Widget, file: StreamingFile, progress: (Double) -> Unit,
): String {
    val path = widget.attr("action") ?: return "failed"
    if (!localAction(path)) return "failed"
    val field = widget.attr("name") ?: return "failed"
    val limit = widget.attr("maxBytes")?.toLongOrNull()?.coerceIn(1, 268435456) ?: 1048576L
    if (file.size != null && file.size > limit) return "tooLarge"
    val epoch = generation
    val h = headers()
    val boundary = "perk-" + java.util.UUID.randomUUID()
    val result = withContext(Dispatchers.IO) {
        suspendCancellableCoroutine<String> { cont ->
            val http = java.net.URI(server + path).toURL().openConnection() as HttpURLConnection
            cont.invokeOnCancellation { http.disconnect() }
            try {
                http.requestMethod = "POST"
                http.instanceFollowRedirects = false
                http.connectTimeout = 15000
                http.readTimeout = 30000
                http.useCaches = false
                h.forEach { (k, v) -> http.setRequestProperty(k, v) }
                http.setRequestProperty("Content-Type", "multipart/form-data; boundary=$boundary")
                http.doOutput = true
                http.setChunkedStreamingMode(65536)
                http.outputStream.buffered(65536).use { out ->
                    fun line(s: String) = out.write((s + "\r\n").toByteArray())
                    for (arg in widget.fields.orEmpty()) {
                        val text = arg.text ?: continue
                        line("--$boundary")
                        line("Content-Disposition: form-data; name=\"" + arg.name + "\"")
                        line("")
                        line(text)
                    }
                    val name = file.name.map { if (it.code < 32 || it in "\"\\/") '_' else it }.joinToString("")
                    val mime = file.mime.takeIf { it.matches(Regex("[a-zA-Z0-9.+_-]+/[a-zA-Z0-9.+_-]+")) } ?: "application/octet-stream"
                    line("--$boundary")
                    line("Content-Disposition: form-data; name=\"$field\"; filename=\"$name\"")
                    line("Content-Type: $mime")
                    line("")
                    file.open().use { input ->
                        var total = 0L
                        val bytes = ByteArray(65536)
                        while (cont.isActive) {
                            val n = input.read(bytes)
                            if (n < 0) break
                            if (n == 0) throw java.io.IOException("Empty upload chunk")
                            total += n
                            if (total > limit) {
                                cont.resume("tooLarge")
                                return@suspendCancellableCoroutine
                            }
                            out.write(bytes, 0, n)
                            if (file.size != null && file.size > 0) progress((total.toDouble() / file.size).coerceAtMost(1.0))
                        }
                        if (!cont.isActive) return@suspendCancellableCoroutine
                    }
                    line("")
                    line("--$boundary--")
                }
                val ok = http.responseCode == 200 && http.inputStream.use {
                    val response = readSelection(it, 65536) ?: return@use false
                    Json.parse(Routes.utf8(response))["uploaded"]?.bool == true
                }
                if (ok) progress(1.0)
                cont.resume(if (ok) "uploaded" else "failed")
            } catch (e: Exception) {
                if (cont.isActive) cont.resumeWithException(e)
            } finally {
                http.disconnect()
            }
        }
    }
    return if (epoch == generation && h == headers()) result else "cancelled"
}
