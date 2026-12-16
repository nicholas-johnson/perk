package dev.perk.core

import java.net.HttpURLConnection
import java.net.URL
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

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
) {
    /** `https://example.com`, with no trailing slash. */
    val server: String = server.trimEnd('/')

    /**
     * A path on the server as a full URL. A URL that is already full is
     * returned as it is, and `//host/path` gets `https:`.
     */
    fun url(href: String): String = when {
        href.startsWith("//") -> "https:$href"
        href.startsWith("/") -> server + href
        else -> href
    }

    private fun headers(): MutableMap<String, String> {
        val h = linkedMapOf("Perk-Client" to "native", "Perk-App-Version" to version, "Accept" to "application/json")
        val token = tokens.token
        if (!token.isNullOrEmpty()) h["Authorization"] = "Bearer $token"
        return h
    }

    private suspend fun send(request: HttpRequest): Answer<Json> {
        val response = try {
            withContext(io) { transport.send(request) }
        } catch (e: Exception) {
            return Answer.Failed(Failure.Message("The server could not be reached. Check your connection and try again."))
        }
        val body = try {
            Json.parse(Routes.utf8(response.body))
        } catch (e: Json.ParseError) {
            null
        }
        if (response.status in 200..299) {
            return if (body != null) Answer.Ok(body) else Answer.Failed(Failure.Message("The server sent an answer this app could not read."))
        }
        val said = body?.get("error")?.string
        return Answer.Failed(
            when (response.status) {
                401 -> {
                    // The token, if there was one, no longer names a session.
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
        val relative = Routes.dataUrl(path, query, source)
        return when (val answer = send(HttpRequest("GET", server + relative, headers(), null))) {
            is Answer.Ok -> Answer.Ok(answer.value["s"]?.obj ?: emptyMap())
            is Answer.Failed -> answer
        }
    }

    /** Side-effect free for the local session. A save can never sign in or navigate. */
    internal suspend fun savePreference(action: String, key: String, value: String, id: String): Boolean {
        if (!action.startsWith('/') || action.startsWith("//") || '\\' in action) return false
        val h = headers()
        h["Content-Type"] = "application/x-www-form-urlencoded"
        h["Perk-Save"] = "1"
        val body = Routes.formEncode(listOf(Field("key", key), Field("value", value), Field("write_id", id)))
        val request = HttpRequest("POST", server + action, h, body.toByteArray())
        return try {
            val response = withContext(io) { transport.send(request) }
            if (response.status !in 200..299) return false
            val result = Json.parse(Routes.utf8(response.body))
            result["type"]?.string == "success" && result["token"] == null && result["redirect"] == null
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (_: Exception) {
            false
        }
    }

    /**
     * Posts a `<Button action>`. The token the server answers with replaces
     * the stored one: signing in sets it, signing out clears it.
     */
    suspend fun post(action: String, fields: List<Field>): Answer<PostResult> {
        val h = headers()
        h["Content-Type"] = "application/x-www-form-urlencoded"
        val body = Routes.formEncode(fields).toByteArray(Charsets.UTF_8)
        return when (val answer = send(HttpRequest("POST", url(action), h, body))) {
            is Answer.Ok -> {
                val token = answer.value["token"]
                if (token != null) tokens.token = token.string
                Answer.Ok(PostResult(answer.value["redirect"]?.string))
            }
            is Answer.Failed -> answer
        }
    }
}
