package dev.perk.core

import java.io.File
import java.io.FileOutputStream
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/** Store the complete snapshot, outbox, and applied feed position in one file. */
internal class LocalCollection(spec: Json, private val client: Client, private val home: File,
                               private val scope: CoroutineScope) {
    val name = requireNotNull(spec["name"]?.string)
    private val path = requireNotNull(spec["path"]?.string)
    private val status = requireNotNull(spec["status"]?.string)
    private val live = spec["live"]?.bool == true
    private val site = digest(client.server, client.linkHost.orEmpty(), client.profile.orEmpty(), path, name)
    private fun session() = digest(client.server, client.linkHost.orEmpty(), client.profile.orEmpty(), client.tokens.token.orEmpty())
    private val identity = session()
    private val grant = home.resolve("grant-" + digest(site, identity))
    private var owner = ""
    private val file get() = home.resolve(digest(site, owner))
    private var store = emptyMap<String, Json>()
    private var online = false
    private var until = 0.0
    private var job: Job? = null
    private var expiry: Job? = null
    private val now get() = System.currentTimeMillis() / 1000.0
    private val accessible get() = owner.isNotEmpty() && (until > now || (online && until == 0.0))
    private val queue get() = store["queue"]?.array.orEmpty()
    private val cursor get() = store["cursor"]?.number ?: 0.0
    internal fun pending(): Json? {
        val blocked = queue.filter { it["conflict"] != null }.map { it["id"] }.toSet()
        return queue.firstOrNull { it["id"] !in blocked }
    }

    init {
        if (grant.exists()) runCatching {
            val g = Json.parse(grant.readText())
            val t = g["until"]?.number ?: 0.0
            if (t > now) { restore(requireNotNull(g["owner"]?.string)); until = t }
        }.onFailure { owner = "" }
    }

    private fun restore(key: String) {
        owner = key
        store = if (file.exists()) requireNotNull(Json.parse(file.readText()).obj).also {
            require(it["owner"]?.string == key)
        } else mapOf("owner" to Json.Str(key))
    }

    private fun write(target: File, value: Map<String, Json>) {
        home.mkdirs()
        val temp = File.createTempFile("sync", ".tmp", home)
        try {
            FileOutputStream(temp).use { out -> out.write(Json.Obj(value).encoded().toByteArray()); out.fd.sync() }
            Files.move(temp.toPath(), target.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
        } finally { temp.delete() }
    }

    private fun commit(next: Map<String, Json>) { write(file, next); store = next }

    private fun rows(): List<Json> {
        val rows = store["records"]?.array.orEmpty().associateBy { it["id"] }.toMutableMap()
        for (change in queue) {
            val id = change["id"] ?: continue
            val patch = change["patch"]?.obj
            if (patch == null) rows.remove(id)
            else {
                val original = if (rows[id]?.get("deleted")?.bool == true) change["original"] else rows[id]
                rows[id] = Json.Obj((original?.obj.orEmpty() + patch + mapOf("pending" to Json.Bool(true), "id" to id)) - "deleted")
            }
        }
        return rows.values.filter { it["deleted"]?.bool != true }
    }

    fun apply(screen: Screen) {
        val active = accessible
        val events = if (active) store["events"]?.array.orEmpty() else emptyList()
        val read = store["read"]?.number ?: 0.0
        screen.set(name, Val.of(Json.Arr(if (active) rows() else emptyList())))
        screen.set(status, Val.of(Json.Obj(mapOf(
            "locked" to Json.Bool(!active), "online" to Json.Bool(online),
            "pending" to Json.Num(if (active) queue.size.toDouble() else 0.0),
            "conflicts" to Json.Arr(if (active) queue.filter { it["conflict"] != null } else emptyList()),
            "events" to Json.Arr(events), "gap" to Json.Bool(active && store["gap"]?.bool == true),
            "unread" to Json.Num(events.count { (it["sequence"]?.number ?: 0.0) > read }.toDouble())
        ))))
    }

    fun edit(effect: String, args: List<Json>): Json {
        if (!accessible || args.firstOrNull()?.string != name) return outcome("locked")
        val next = store.toMutableMap()
        val q = queue.toMutableList()
        val fields = args.lastOrNull()?.obj
        if (fields?.containsKey("id") == true && fields["id"]?.string.isNullOrEmpty()) return outcome("invalid")
        if (effect == "delete" && args.lastOrNull()?.string == null) return outcome("invalid")
        val id = fields?.get("id")?.string ?: args.getOrNull(1)?.string ?: UUID.randomUUID().toString()
        val base = store["records"]?.array?.find { it["id"]?.string == id }?.get("revision") ?: Json.Num(0.0)
        fun change(key: String, patch: Json, revision: Json) = Json.Obj(mapOf(
            "original" to (rows().find { it["id"]?.string == key } ?: Json.Null),
            "op" to Json.Str(UUID.randomUUID().toString()), "id" to Json.Str(key), "base" to revision, "patch" to patch
        ))
        val reserved = setOf("id", "revision", "pending", "deleted", "conflict")
        when (effect) {
            "put" -> {
                val patch = (fields ?: return outcome("invalid")) - reserved
                if (patch.isEmpty()) return outcome("invalid")
                q.add(change(id, Json.Obj(patch), base))
            }
            "delete" -> q.add(change(id, Json.Null, base))
            "read" -> { next["read"] = Json.Num(cursor); next["gap"] = Json.Bool(false) }
            "resolve" -> {
                val choice = args.getOrNull(2)?.string
                if (q.none { it["id"]?.string == id && it["conflict"] != null }) return outcome("invalid")
                val local = rows().find { it["id"]?.string == id }?.obj
                q.removeAll { it["id"]?.string == id }
                when (choice) {
                    "new" -> q.add(change(UUID.randomUUID().toString(), Json.Obj((local ?: return outcome("invalid")) - reserved), Json.Num(0.0)))
                    "retry" -> q.add(change(id, local?.let { Json.Obj(it - reserved) } ?: Json.Null, base))
                    "server" -> Unit
                    else -> return outcome("invalid")
                }
            }
            "sync" -> Unit
            else -> return outcome("invalid")
        }
        next["queue"] = Json.Arr(q)
        try { commit(next) } catch (_: Exception) { return outcome("failed") }
        return outcome("success", Json.Obj(mapOf("id" to Json.Str(id))))
    }

    internal fun accept(reply: Json, submitted: Json?) {
        val data = requireNotNull(reply["data"])
        val key = requireNotNull(data["owner"]?.string)
        val records = requireNotNull(data["records"]?.array)
        val seq = requireNotNull(data["cursor"]?.number)
        val incoming = requireNotNull(data["events"]?.array)
        val lifetime = requireNotNull(data["lifetime"])
        require(key.isNotEmpty())
        if (key != owner) { require(submitted == null); restore(key) }
        require(seq >= cursor)
        val next = store.toMutableMap()
        val q = queue.toMutableList()
        if (submitted != null) {
            val i = q.indexOf(submitted)
            require(i >= 0)
            val id = submitted["id"]
            if (reply["status"]?.string == "conflict") {
                q[i] = Json.Obj(submitted.obj.orEmpty() + ("conflict" to (records.find { it["id"] == id } ?: Json.Null)))
            } else {
                val rev = requireNotNull(data["ack"]?.number)
                q.removeAt(i)
                val j = q.indexOfFirst { it["id"] == id }
                // Never let a second queued edit overwrite an unseen merged field.
                if (j >= 0 && data["merged"]?.bool != true) q[j] = Json.Obj(q[j].obj.orEmpty() + ("base" to Json.Num(rev)))
            }
        }
        val events = store["events"]?.array.orEmpty().toMutableList()
        if (data["gap"]?.bool == true) { next["gap"] = Json.Bool(true); events.clear() }
        for (event in incoming) {
            if ((event["sequence"]?.number ?: 0.0) > (events.lastOrNull()?.get("sequence")?.number ?: 0.0)) events.add(event)
        }
        next["queue"] = Json.Arr(q)
        val retain = data["retain"]?.number?.toInt()?.coerceAtLeast(0) ?: events.size
        next["events"] = Json.Arr(events.takeLast(retain))
        next["cursor"] = Json.Num(seq)
        next["records"] = Json.Arr(records)
        commit(next)
        val seconds = lifetime.number ?: 0.0
        until = if (lifetime.isNull) 253402300799.0 else if (seconds > 0) now + seconds else 0.0
        write(grant, mapOf("owner" to Json.Str(key), "until" to Json.Num(until)))
        online = true
    }

    fun stop() { job?.cancel(); expiry?.cancel(); job = null }
    fun lock() { stop(); grant.delete(); until = 0.0; online = false }

    private fun reject(submitted: Json) {
        val q = queue.toMutableList()
        val server = store["records"]?.array?.find { it["id"] == submitted["id"] } ?: Json.Null
        q[q.indexOf(submitted)] = Json.Obj(submitted.obj.orEmpty() +
            mapOf("conflict" to server, "rejected" to Json.Bool(true)))
        commit(store + ("queue" to Json.Arr(q)))
    }

    private fun scheduleExpiry(changed: () -> Unit) {
        expiry?.cancel()
        if (until > now && until < 253402300799.0) {
            val remaining = ((until - now) * 1000).toLong() + 1
            expiry = scope.launch { delay(remaining); online = false; changed() }
        }
    }

    fun connect(force: Boolean = false, blocked: (Failure) -> Unit, changed: () -> Unit) {
        if (!force && job?.isActive == true) return
        job?.cancel()
        scheduleExpiry(changed)
        job = scope.launch {
            var wait = false
            while (isActive && session() == identity) {
                val change = if (online && accessible) pending() else null
                val request = Json.Obj(mapOf("owner" to Json.Str(owner), "cursor" to Json.Num(cursor),
                    "change" to (change?.obj?.let { Json.Obj(it - "original") } ?: Json.Null), "wait" to Json.Bool(wait && live && change == null)))
                val answer = client.command(path, request)
                if (!isActive) return@launch
                if (answer is Answer.Failed && (answer.failure === Failure.Unauthorized || answer.failure is Failure.UpdateRequired)) {
                    lock()
                    blocked(answer.failure)
                    return@launch
                }
                if (session() != identity) { lock(); changed(); return@launch }
                val reply = (answer as? Answer.Ok)?.value
                when (reply?.get("status")?.string) {
                    "success", "conflict" -> try { accept(reply, change); wait = true }
                        catch (_: Exception) { online = false }
                    "invalid", "failed" -> if (change == null) online = false else try { reject(change) }
                        catch (_: Exception) { online = false }
                    "denied" -> { lock(); changed(); return@launch }
                    else -> online = false
                }
                changed()
                scheduleExpiry(changed)
                if (online && pending() == null && !live) return@launch
                if (!online) delay(3000)
            }
        }
    }
}
