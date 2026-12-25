package dev.perk.core

import java.io.File
import java.net.URI
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.MessageDigest
import java.util.UUID

class ConfigError(message: String) : Exception(message)

/** Every screen the app holds: `screens.json`, as the Perk compiler writes it. */
class Manifest(json: Json) {
    val routes: List<Route>

    /** One document for each route, in the same order. */
    val documents: List<Json>

    /** `404.native.perk`, when the app has one. */
    val notFound: Json?

    init {
        if (json["v"]?.number != 1.0 && json["v"]?.number != DOCUMENT_VERSION.toDouble()) {
            throw ConfigError("screens.json is for another version of the Perk runtime. Build the app again with `perk native`.")
        }
        val routes = ArrayList<Route>()
        val documents = ArrayList<Json>()
        for (screen in json["screens"]?.array ?: emptyList()) {
            val path = screen["path"]?.string ?: continue
            val document = screen["document"] ?: continue
            routes.add(Route(path, (screen["params"]?.array ?: emptyList()).mapNotNull { it.string }, (screen["optional"]?.array ?: emptyList()).mapNotNull { it.string }))
            documents.add(document)
        }
        this.routes = routes
        this.documents = documents
        notFound = json["not_found"]?.takeIf { !it.isNull }
    }

    /** True when both hold the same screens. */
    fun sameAs(other: Manifest): Boolean = routes == other.routes && documents == other.documents && notFound == other.notFound
}

/** What `perk native` writes beside the screens: `perk.json`. */
class AppConfig(
    server: String,
    /** The app's version, from `[native] version`. */
    val version: String,
    /** `[server] login_path`. A `401` opens this screen. */
    val loginPath: String = "/login",
    /**
     * A debug build made by `perk native run`. It may talk to this machine
     * over http, and it redraws when `perk dev` rebuilds.
     */
    val dev: Boolean = false,
    val navigation: Navigation = Navigation(),
    /** Opt in to a random, server-scoped installation identifier. */
    val installationId: Boolean = false,
    val themes: Map<String, Json> = emptyMap(),
) {
    /** `https://example.com`, with no trailing slash. */
    val server: String = server.trimEnd('/')

    init {
        val uri = try {
            URI(this.server)
        } catch (e: Exception) {
            null
        }
        val scheme = uri?.scheme?.lowercase()
        val host = uri?.host?.lowercase()
        if (this.server.isNotEmpty() && (scheme == null || host.isNullOrEmpty())) {
            throw ConfigError("`[native] server` in perk.toml is `${this.server}`, which is not a URL. Write it as `https://example.com`.")
        }
        // A phone on a network it does not control must not send a session
        // token in the clear. Only a debug build may, and only to the
        // machine it was built on: `10.0.2.2` is that machine, as the
        // Android emulator sees it.
        val local = host in listOf("localhost", "127.0.0.1", "[::1]", "::1", "10.0.2.2")
        if (this.server.isNotEmpty() && !(scheme == "https" || (scheme == "http" && dev && local))) {
            throw ConfigError("`[native] server` in perk.toml is `${this.server}`. A release build only talks to an `https://` server.")
        }
    }

    /** Android supplies its app-private noBackupFilesDir, shared by the activity and push service. */
    internal fun installation(directory: File): UUID? {
        if (!installationId) return null
        return installationFor(server, directory)
    }

    companion object {
        @Synchronized
        private fun installationFor(server: String, directory: File): UUID {
            val key = MessageDigest.getInstance("SHA-256").digest(server.toByteArray())
                .joinToString("") { (it.toInt() and 255).toString(16).padStart(2, '0') }
            val target = File(directory, "perk-install-$key")
            if (target.length() == 36L) {
                val saved = target.readText()
                val id = runCatching { UUID.fromString(saved) }.getOrNull()
                if (id != null && id.version() == 4 && id.variant() == 2 && id.toString() == saved) return id
            }
            val id = UUID.randomUUID()
            val temp = File.createTempFile("perk-install-", ".tmp", directory)
            try {
                temp.writeText(id.toString())
                Files.move(temp.toPath(), target.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
            } finally {
                temp.delete()
            }
            return id
        }

        /**
         * Reads `perk.json`. With [allowDev] false, `dev` in the file is
         * ignored: a release build is never a debug build, whatever the
         * file says.
         */
        fun of(json: Json, allowDev: Boolean = true): AppConfig {
            val server = json["server"]?.string.orEmpty()
            if (server.isEmpty() && json["local"]?.bool != true) {
                throw ConfigError("perk.json has no `server`. Set `[native] server` in perk.toml and build the app again.")
            }
            return AppConfig(
                server, json["version"]?.string ?: "0.0.0", json["login_path"]?.string ?: "/login",
                allowDev && (json["dev"]?.bool ?: false), Navigation.of(json),
                themes = json["themes"]?.obj.orEmpty(),
                installationId = json["installation_id"]?.bool == true,
            )
        }
    }
}
