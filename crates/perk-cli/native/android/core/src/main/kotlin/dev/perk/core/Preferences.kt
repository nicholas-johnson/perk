package dev.perk.core

import java.security.MessageDigest
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.yield

/** A private, per-app store. Credentials belong exclusively to TokenStore. */
interface PreferenceStore {
    fun read(key: String): PreferenceValue?
    fun write(key: String, value: PreferenceValue)
}

data class PreferenceValue(val value: String, val pending: String?, val action: String?, val manualOnly: Boolean = false)

internal class MemoryPreferences : PreferenceStore {
    private val entries = mutableMapOf<String, PreferenceValue>()
    override fun read(key: String) = entries[key]
    override fun write(key: String, value: PreferenceValue) { entries[key] = value }
}

internal class PreferenceRecord(var local: String, var pending: String? = null) {
    var active: String? = null
        private set

    fun edit(id: String, value: String) {
        local = value
        pending = id
    }

    fun begin(): String? {
        if (active != null) return null
        active = pending
        return active
    }

    fun finish(id: String, success: Boolean, retryable: Boolean): Boolean {
        if (active != id) return false
        active = null
        if (pending != id) return false
        if (success || !retryable) pending = null
        return true
    }

    fun restart(retryable: Boolean) {
        active = null
        if (!retryable) pending = null
    }
}

internal fun digest(vararg parts: String): String {
    val hash = MessageDigest.getInstance("SHA-256")
    for (part in parts) {
        hash.update("${part.length}:".toByteArray())
        hash.update(part.toByteArray())
    }
    return hash.digest().joinToString("") { (it.toInt() and 255).toString(16).padStart(2, '0') }
}

/** Serialise requests per key. The queue outlives an individual screen. */
internal class Preferences(
    private val client: Client,
    private val store: PreferenceStore,
    private val scope: CoroutineScope,
) {
    private val entries = mutableMapOf<String, Entry>()
    private fun identity() = client.profile?.let {
        digest(client.server, client.tokens.token.orEmpty(), client.linkHost.orEmpty(), it)
    } ?: client.linkHost?.let { digest(client.server, client.tokens.token.orEmpty(), it) }
        ?: digest(client.server, client.tokens.token.orEmpty())
    // Retryable writes remain on disk under their original host until it reopens.
    val hasPendingOnce get() = entries.values.any { it.hasPendingOnce }
    private var owner = identity()

    fun reconcileIdentity() {
        val current = identity()
        if (owner == current) return
        for (entry in entries.values) entry.stop()
        entries.clear()
        owner = current
    }

    fun flush() {
        reconcileIdentity()
        for (entry in entries.values.toList()) entry.flush()
    }

    fun bind(widget: ResolvedNode.Widget): Entry? {
        reconcileIdentity()
        val key = widget.attr("key")?.takeIf { it.isNotEmpty() } ?: return null
        val profile = widget.attr("scope").orEmpty()
        val action = widget.attr("action")
        val retryable = widget.has("retryable")
        val address = digest(owner, profile, key, action.orEmpty(), retryable.toString())
        return entries.getOrPut(address) { Entry(address, profile, key, action, retryable) }
    }

    inner class Entry(
        private val address: String,
        val profile: String,
        private val key: String,
        val action: String?,
        val retryable: Boolean,
    ) {
        private val saved = store.read(address)
        private val record = PreferenceRecord(saved?.value.orEmpty(),
            saved?.pending?.takeIf { retryable && saved.action == action && action != null })
        var local: String? = saved?.value
            private set
        var report: ((String, String) -> Unit)? = null
        private var revision = 0L
        private var timer: Job? = null
        private var request: Job? = null
        private var retries = if (saved?.manualOnly == true) 4 else 0

        val hasPendingOnce get() = !retryable && record.pending != null

        fun stop() {
            timer?.cancel()
            request?.cancel()
            report = null
            record.restart(retryable)
        }

        private fun current() = entries[address] === this && owner == identity()

        private fun save() {
            store.write(address, PreferenceValue(record.local, record.pending?.takeIf { retryable }, action, retries == 4))
        }

        fun edit(value: String) {
            if (!current()) return
            revision++
            local = value
            if (action == null) record.local = value else record.edit(UUID.randomUUID().toString(), value)
            retries = 0
            save()
            status(if (action == null) "saved" else "queued")
            schedule(750)
        }

        private fun status(value: String, event: String = "status") {
            val snapshot = revision
            val listener = report ?: return
            scope.launch {
                // Never send a status handler recursively during resolution.
                yield()
                if (current() && revision == snapshot && report === listener) listener(event, value)
            }
        }

        fun retry(manual: Boolean = false) {
            if (!retryable || record.pending == null || record.active != null) return
            if (!manual && retries == 4) return status("failed")
            if (manual) {
                retries = 0
                save()
            }
            schedule(0)
        }

        fun flush() {
            if (retries < 4 && (timer?.isActive == true || report != null)) schedule(0)
        }

        private fun schedule(wait: Long) {
            if (action == null || record.pending == null || record.active != null) return
            timer?.cancel()
            timer = scope.launch {
                yield()
                delay(wait)
                if (!current()) return@launch
                val id = record.begin() ?: return@launch
                val value = record.local
                status("saving")
                request = scope.launch send@ {
                    if (!current()) return@send
                    val result = client.savePreference(action, key, value, id, profile)
                    if (!current()) return@send
                    val ok = result == Client.SaveResult.SUCCESS
                    val canReplay = retryable && result == Client.SaveResult.TRANSIENT
                    if (!record.finish(id, ok, retryable)) {
                        schedule(750)
                        return@send
                    }
                    if (ok) {
                        status(value, "saved")
                        status("saved")
                    } else if (canReplay && retries < 3) {
                        retries++
                        status("retrying")
                        schedule(1000L shl retries)
                    } else {
                        retries = 4
                        status("failed")
                    }
                    save()
                }
            }
        }
    }
}
