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

data class PreferenceValue(val value: String, val pending: String?, val action: String?)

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

private fun digest(vararg parts: String): String {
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
    private fun identity() = digest(client.server, client.tokens.token.orEmpty())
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
        val address = digest(owner, widget.attr("scope").orEmpty(), key)
        val action = widget.attr("action")
        val retryable = widget.has("retryable")
        val previous = entries[address]
        if (previous != null && previous.action == action && previous.retryable == retryable) return previous
        previous?.stop()
        return Entry(address, key, action, retryable).also { entries[address] = it }
    }

    inner class Entry(
        private val address: String,
        private val key: String,
        val action: String?,
        val retryable: Boolean,
    ) {
        private val saved = store.read(address)
        private val record = PreferenceRecord(saved?.value.orEmpty(),
            saved?.pending?.takeIf { retryable && saved.action == action && action != null })
        var local: String? = saved?.value
            private set
        var report: ((String) -> Unit)? = null
        private var timer: Job? = null
        private var request: Job? = null
        private var retries = 0

        fun stop() {
            timer?.cancel()
            request?.cancel()
            report = null
        }

        private fun current() = entries[address] === this && owner == identity()

        private fun save() {
            store.write(address, PreferenceValue(record.local, record.pending?.takeIf { retryable }, action))
        }

        fun edit(value: String) {
            if (!current()) return
            local = value
            if (action == null) record.local = value else record.edit(UUID.randomUUID().toString(), value)
            save()
            retries = 0
            status(if (action == null) "saved" else "queued")
            schedule(750)
        }

        private fun status(value: String) {
            val snapshot = local
            scope.launch {
                // Never send a status handler recursively during resolution.
                yield()
                if (current() && local == snapshot) report?.invoke(value)
            }
        }

        fun retry() {
            if (!retryable || record.pending == null || record.active != null) return
            retries = 1
            schedule(0)
        }

        fun flush() {
            if (timer?.isActive == true || retryable) schedule(0)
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
                status(if (retries > 0) "retrying" else "saving")
                request = scope.launch {
                    val ok = client.savePreference(action, key, value, id)
                    if (!current()) return@launch
                    if (!record.finish(id, ok, retryable)) {
                        schedule(0)
                        return@launch
                    }
                    save()
                    if (ok) status("saved")
                    else if (retryable && retries == 0) {
                        retries++
                        schedule(2000)
                    } else status("failed")
                }
            }
        }
    }
}
