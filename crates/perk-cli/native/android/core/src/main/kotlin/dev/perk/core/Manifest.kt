package dev.perk.core

import java.net.URI

class ConfigError(message: String) : Exception(message)

/** Every screen the app holds: `screens.json`, as the Perk compiler writes it. */
class Manifest(json: Json) {
    val routes: List<Route>

    /** One document for each route, in the same order. */
    val documents: List<Json>

    /** `404.native.perk`, when the app has one. */
    val notFound: Json?

    init {
        if (json["v"]?.number != DOCUMENT_VERSION.toDouble()) {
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
        if (scheme == null || host.isNullOrEmpty()) {
            throw ConfigError("`[native] server` in perk.toml is `${this.server}`, which is not a URL. Write it as `https://example.com`.")
        }
        // A phone on a network it does not control must not send a session
        // token in the clear. Only a debug build may, and only to the
        // machine it was built on: `10.0.2.2` is that machine, as the
        // Android emulator sees it.
        val local = host in listOf("localhost", "127.0.0.1", "[::1]", "::1", "10.0.2.2")
        if (!(scheme == "https" || (scheme == "http" && dev && local))) {
            throw ConfigError("`[native] server` in perk.toml is `${this.server}`. A release build only talks to an `https://` server.")
        }
    }

    companion object {
        /**
         * Reads `perk.json`. With [allowDev] false, `dev` in the file is
         * ignored: a release build is never a debug build, whatever the
         * file says.
         */
        fun of(json: Json, allowDev: Boolean = true): AppConfig {
            val server = json["server"]?.string
            if (server.isNullOrEmpty()) {
                throw ConfigError("perk.json has no `server`. Set `[native] server` in perk.toml and build the app again.")
            }
            return AppConfig(server, json["version"]?.string ?: "0.0.0", json["login_path"]?.string ?: "/login", allowDev && (json["dev"]?.bool ?: false), Navigation.of(json))
        }
    }
}
