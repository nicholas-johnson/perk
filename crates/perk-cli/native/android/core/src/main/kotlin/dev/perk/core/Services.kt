package dev.perk.core

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.yield

interface ServiceBinding {
    fun refresh(request: ResolvedNode.Widget, active: Boolean, emit: (String, String) -> Unit)
    suspend fun dispatch(command: Json): Json
    fun close()
}

class ServiceStore {
    private val objects = mutableMapOf<String, Any>()
    private val cleanups = mutableListOf<() -> Unit>()
    @Suppress("UNCHECKED_CAST")
    fun <T : Any> get(key: String, dispose: (T) -> Unit = {}, create: () -> T): T =
        objects.getOrPut(key) { create().also { value -> cleanups.add { dispose(value) } } } as T
    internal fun reset() {
        val previous = cleanups.toList()
        cleanups.clear()
        objects.clear()
        previous.forEach { it() }
    }
}

internal class ServiceRegistry {
    private class Entry(val binding: ServiceBinding?, var request: ResolvedNode.Widget, var active: Boolean)
    private val entries = mutableMapOf<String, Entry>()
    private var owner: List<Any?>? = null

    fun update(requests: List<ResolvedNode.Widget>, session: ScreenSession, app: AppModel, active: Boolean, scope: CoroutineScope) {
        fun identity() = listOf(app.client.generation, app.client.tokens.token, app.client.profile)
        if (owner != identity()) {
            close()
            owner = identity()
        }
        val ids = requests.mapTo(mutableSetOf()) { it.id }
        for (id in entries.keys - ids) entries.remove(id)?.binding?.close()
        for (request in requests) {
            if (request.widget == "Appearance") continue
            val id = request.id
            val name = request.attr("name")
            val old = entries[id]
            if (old != null && (old.request.attr("identity") != request.attr("identity") ||
                    old.request.attr("name") != name || request.has("invalidProperty"))) {
                entries.remove(id)?.binding?.close()
            }
            if (request.has("invalidProperty")) continue
            val previous = entries[id]
            if (previous?.request?.attrs == request.attrs && previous.active == active) continue
            val entry = entries.getOrPut(id) { Entry(name?.let { app.makeService?.invoke(app, session, it) }, request, active) }
            entry.request = request
            entry.active = active
            fun emit(event: String, value: String) {
                scope.launch {
                    yield()
                    if (entries[id] !== entry || app.view.value.stack.lastOrNull() !== session || owner != identity()) return@launch
                    if (request.widget == "Effect" && (!entry.active || entry.request.attrs != request.attrs)) return@launch
                    session.send(id, event, value)
                }
            }
            if (request.widget == "Effect") {
                if (active) emit("run", request.attr("watch").orEmpty())
            } else entry.binding?.refresh(request, active, ::emit)
        }
    }

    suspend fun dispatch(name: String, command: Json): Json {
        val entry = entries.values.singleOrNull { (it.request.attr("channel") ?: it.request.attr("name")) == name }
            ?: return outcome("unavailable")
        val result = entry.binding?.dispatch(command) ?: return outcome("unavailable")
        return if (entries[entry.request.id] === entry) result else outcome("cancelled")
    }

    fun close() {
        val previous = entries.values.toList()
        entries.clear()
        previous.forEach { it.binding?.close() }
    }
}
