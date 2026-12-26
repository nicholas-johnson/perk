package dev.perk.core

import java.io.File
import java.io.FileOutputStream
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.withContext
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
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
    private val site = digest(client.server, client.linkHost.orEmpty(), client.profile.orEmpty(), path, spec["id"]?.string ?: name)
    private fun session() = digest(client.server, client.linkHost.orEmpty(), client.profile.orEmpty(), client.tokens.token.orEmpty())
    private val identity = session()
    private val grant = home.resolve("grant-" + digest(site, identity))
    private var owner = ""
    private val file get() = home.resolve(digest(site, owner))
    private var store = emptyMap<String, Json>()
    private var version = ListVersion()
    private var online = false
    private var onlineOnly = false
    private val early = spec["publication"]?.string == "early"
    private var failedFile:Json = Json.Null
    private var progress = 0.0
    private var transferState = "idle"
    private val drafts get() = store["drafts"]?.array.orEmpty()
    private val pausedFiles get() = store["paused"]?.array.orEmpty().toSet()
    private fun asset(id:String) = home.resolve(digest(site,owner,id)+".blob")
    suspend fun attachment(id: String): ByteArray? {
        val handle = Json.Str(id)
        if (!accessible || (handle !in drafts && rows().none { handle in it["attachments"]?.array.orEmpty() })) return null
        val file = asset(id)
        val data = withContext(Dispatchers.IO) { runCatching { file.readBytes() }.getOrNull() }
        return data?.takeIf { accessible && asset(id) == file }
    }

    suspend fun capture(bytes:ByteArray):String? = writer.withLock {
        if (!accessible || bytes.isEmpty() || bytes.size>16777216) return null
        val id = UUID.randomUUID().toString()
        val target = asset(id)
        try {
            withContext(Dispatchers.IO) {
                home.mkdirs()
                FileOutputStream(target).use { it.write(bytes);it.fd.sync() }
            }
            check(accessible)
            commit(store + ("drafts" to Json.Arr(drafts + Json.Str(id))))
            id
        } catch (_:Exception) { target.delete();null }
    }

    val hasTransfer get() = path.isNotEmpty() && !onlineOnly && accessible && !pending()?.get("patch")?.get("attachments")?.array.isNullOrEmpty()
    private suspend fun stage(op:Json, changed:()->Unit) {
        val files=op["patch"]?.get("attachments")?.array ?: return
        if (op["early"]?.bool==true || files.isEmpty()) return
        transferState="uploading"
        progress=0.0
        for ((index,item) in files.withIndex()) {
            failedFile=item
            val file=asset(requireNotNull(item.string))
            val size=file.length()
            check(size in 1L..16777216L)
            var offset=0L
            java.io.RandomAccessFile(file,"r").use { input ->
                while (offset<size) {
                    check(online && accessible && session()==identity)
                    val encoded=withContext(Dispatchers.IO) {
                        input.seek(offset)
                        val bytes=ByteArray(minOf(32768L,size-offset).toInt())
                        input.readFully(bytes)
                        java.util.Base64.getEncoder().encodeToString(bytes)
                    }
                    val request=Json.Obj(mapOf("owner" to Json.Str(owner),"upload" to Json.Obj(mapOf(
                        "id" to item, "size" to Json.Num(size.toDouble()), "offset" to Json.Num(offset.toDouble()),
                        "bytes" to Json.Str(encoded)))))
                    val reply=(client.command(path,request) as? Answer.Ok)?.value
                    val next=requireNotNull(reply?.get("data")?.get("offset")?.number).toLong()
                    check(next>offset && next<=size)
                    offset=next
                    val value=(index+offset.toDouble()/size)/files.size
                    if (value-progress>=0.05 || value==1.0) {progress=value;changed()}
                }
            }
        }
        failedFile=Json.Null
        transferState="publishing"
    }

    private val writer = Mutex()
    private var until = 0.0
    private var job: Job? = null
    private var expiry: Job? = null
    private val now get() = System.currentTimeMillis() / 1000.0
    private val accessible get() = owner.isNotEmpty() && until > now && (!onlineOnly || online) && (path.isEmpty() || session() == identity)
    private val queue get() = store["queue"]?.array.orEmpty()
    private val cursor get() = store["cursor"]?.number ?: 0.0
    internal fun pending(): Json? {
        val blocked = queue.filter { it["conflict"] != null }.map { it["id"] }.toSet()
        val paused = pausedFiles
        return queue.firstOrNull { it["id"] !in blocked && it["id"] !in paused }
    }

    init {
        if (path.isEmpty()) runCatching {
            restore("local")
            until = 253402300799.0
        }.onFailure { owner = "" }
        else if (grant.exists()) runCatching {
            val g = Json.parse(grant.readText())
            val t = g["until"]?.number ?: 0.0
            if (t > now) { restore(requireNotNull(g["owner"]?.string)); until = t }
        }.onFailure { owner = "" }
    }

    private fun restore(key: String) {
        version = ListVersion()
        owner = key
        store = if (file.exists()) requireNotNull(Json.parse(file.readText()).obj).also {
            require(it["owner"]?.string == key)
        } else mapOf("owner" to Json.Str(key))
    }

    private suspend fun write(target: File, value: Map<String, Json>) = withContext(Dispatchers.IO + NonCancellable) {
        home.mkdirs()
        val temp = File.createTempFile("sync", ".tmp", home)
        try {
            FileOutputStream(temp).use { out -> out.write(Json.Obj(value).encoded().toByteArray()); out.fd.sync() }
            Files.move(temp.toPath(), target.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
        } finally { temp.delete() }
    }

    private suspend fun commit(value: Map<String, Json>, edited: String? = null) {
        val next = value + ("format" to Json.Num(19.0))
        write(file, next)
        store = next
        version = version.editing(edited)
    }

    private fun rows(): List<Json> {
        val rows = store["records"]?.array.orEmpty().associateBy { it["id"] }.toMutableMap()
        for (change in queue) {
            val id = change["id"] ?: continue
            val patch = change["patch"]?.obj
            if (patch == null) rows.remove(id)
            else {
                val original = if (rows[id]?.get("deleted")?.bool == true) change["original"] else rows[id]
                rows[id] = Json.Obj((original?.obj.orEmpty() + patch + mapOf("pending" to Json.Bool(true), "id" to id, "pendingOp" to requireNotNull(change["op"]), "revision" to (original?.get("revision") ?: Json.Num(0.0)))) - "deleted")
            }
        }
        return rows.values.filter { it["deleted"]?.bool != true }
    }

    private fun query(opts: Json): List<Json> {
            val field = opts["field"]?.string
            var result = rows().filter { field == null || it[field] == opts["equals"] }
            opts["sort"]?.string?.let { k ->
                result = result.sortedWith { a,b ->
                    val x = a[k]?.number
                    val y = b[k]?.number
                    if (x != null && y != null) x.compareTo(y)
                    else Val.of(a[k] ?: Json.Null).text.compareTo(Val.of(b[k] ?: Json.Null).text)
                }
            }
            if (opts["descending"]?.bool == true) {
                result = result.reversed()
                if(opts["sort"]?.string=="revision") result=result.sortedByDescending{it["pending"]?.bool==true}
            }
            return result.drop((opts["offset"]?.number?.toInt() ?: 0).coerceAtLeast(0))
                .take((opts["limit"]?.number?.toInt() ?: result.size).coerceAtLeast(0))
        }

    fun apply(screen: Screen, binding: Json? = null) {
        val name = binding?.get("name")?.string ?: this.name
        val status = binding?.get("status")?.string ?: this.status
        val active = accessible
        val events = if (active) store["events"]?.array.orEmpty() else emptyList()
        val read = store["read"]?.number ?: 0.0
        val opts = binding?.get("query")?.string?.let { screen.state[it]?.json()?.obj?.toMutableMap() }
        val items = if(!active) emptyList() else if(opts==null) rows() else {
            for(n in listOf("limit","offset","equalsState")) {
                opts[n]?.string?.let { opts[if(n=="equalsState") "equals" else n] = screen.state[it]?.json() ?: Json.Null }
            }
            query(Json.Obj(opts))
        }
        screen.set(name, Val.of(Json.Arr(items)), version.takeIf { active && binding?.get("query")?.string == null })
        screen.set(status, Val.of(Json.Obj(mapOf(
            "locked" to Json.Bool(!active), "online" to Json.Bool(online),
            "files" to Json.Arr(if (active) drafts else emptyList()),
            "transfer" to Json.Str(if(active) transferState else "idle"),
            "progress" to Json.Num(if(active) progress else 0.0),
            "pending" to Json.Num(if (active) queue.size.toDouble() else 0.0),
            "conflicts" to Json.Arr(if (active) queue.filter { it["conflict"] != null } else emptyList()),
            "events" to Json.Arr(events), "gap" to Json.Bool(active && store["gap"]?.bool == true),
            "unread" to Json.Num(events.count { (it["sequence"]?.number ?: 0.0) > read }.toDouble())
        ))))
    }

    suspend fun edit(effect: String, args: List<Json>): Json = writer.withLock {
        if (!accessible || args.firstOrNull()?.string != name) return outcome("locked")
        if (effect == "query") return outcome("success",Json.Arr(query(args.last())))
        val next = store.toMutableMap()
        val q = queue.toMutableList()
        val fields = args.lastOrNull()?.obj
        if (fields?.containsKey("id") == true && fields["id"]?.string.isNullOrEmpty()) return outcome("invalid")
        val id = fields?.get("id")?.string ?: args.getOrNull(1)?.string ?: UUID.randomUUID().toString()
        fun change(key: String, patch: Json, revision: Json, after: Json? = null) = Json.Obj(mapOf(
            "original" to (rows().find { it["id"]?.string == key } ?: Json.Null),
            "op" to Json.Str(UUID.randomUUID().toString()), "id" to Json.Str(key), "base" to revision, "patch" to patch,
            "early" to Json.Bool(early && !onlineOnly && !patch["attachments"]?.array.isNullOrEmpty()),
            "epoch" to (store["epoch"] ?: Json.Num(0.0))
        ) + (after?.string?.let { mapOf("after" to Json.Str(it)) } ?: emptyMap()))
        val reserved = setOf("fileStatus","fileBatch","failedFile","id", "revision", "pendingOp", "pending", "deleted", "conflict")
        when (effect) {
            "discardFile" -> {
                val file=Json.Str(id)
                if (file !in drafts || q.any { file in it["patch"]?.get("attachments")?.array.orEmpty() } ||
                    rows().any { file in it["attachments"]?.array.orEmpty() }) return outcome("invalid")
                next["drafts"]=Json.Arr(drafts-file)
            }
            "cancelTransfer","retryTransfer" -> {
                val pause=effect=="cancelTransfer"
                val ids=if (pause) pausedFiles + Json.Str(id) else pausedFiles - Json.Str(id)
                next["paused"]=Json.Arr(ids.toList())
                transferState=if(pause) "cancelled" else "queued"
            }
            "put" -> {
                val patch = (fields ?: return outcome("invalid")) - reserved
                patch["attachments"]?.array?.let { handles ->
                    if (!drafts.containsAll(handles)) return outcome("invalid")
                    next["drafts"]=Json.Arr(drafts-handles.toSet())
                }
                val base = fields["revision"] ?: Json.Num(0.0)
                if (patch.isEmpty() || base.number == null) return outcome("invalid")
                q.add(change(id, Json.Obj(patch), base, fields["pendingOp"]))
            }
            "delete" -> {
                if (args.getOrNull(1)?.string == null || args.getOrNull(2)?.number == null) return outcome("invalid")
                q.add(change(id, Json.Null, args[2], args.getOrNull(3)))
            }
            "read" -> { next["read"] = Json.Num(cursor); next["gap"] = Json.Bool(false) }
            "resolve" -> {
                val i = q.indexOfFirst { it["op"] == args.getOrNull(1) && it["conflict"] != null }
                if (i < 0) return outcome("invalid")
                val reviewed = q[i]
                val key = reviewed["id"]?.string ?: return outcome("invalid")
                val patch = reviewed["patch"] ?: return outcome("invalid")
                when (args.getOrNull(2)?.string) {
                    "new" -> {
                        val copy = reviewed["original"]?.obj.orEmpty() + (patch.obj ?: return outcome("invalid"))
                        q[i] = change(UUID.randomUUID().toString(), Json.Obj(copy - reserved), Json.Num(0.0))
                    }
                    "retry" -> {
                        val version = reviewed["conflict"]?.get("revision") ?: return outcome("invalid")
                        if (version.number == null || reviewed["conflict"]?.get("deleted")?.bool == true) return outcome("invalid")
                        q[i] = Json.Obj(change(key, patch, version).obj.orEmpty() + ("reviewed" to Json.Bool(true)))
                    }
                    "server" -> q.removeAt(i)
                    else -> return outcome("invalid")
                }
            }
            "sync" -> Unit
            else -> return outcome("invalid")
        }
        if (path.isEmpty() && q.isNotEmpty()) {
            val op = q.last()
            val records = rows().associateBy { it["id"] }.toMutableMap()
            val key = op["id"] ?: return outcome("invalid")
            val current = records[key]
            if (op["base"] != (current?.get("revision") ?: Json.Num(0.0))) return outcome("conflict")
            val patch = op["patch"]?.obj
            if (patch == null) records.remove(key)
            else records[key] = Json.Obj(current?.obj.orEmpty() + patch + mapOf("id" to key,"revision" to Json.Num(cursor+1)))
            next["records"] = Json.Arr(records.values.toList())
            next["cursor"] = Json.Num(cursor+1)
            q.clear()
        } else if (onlineOnly && effect in setOf("put","delete")) {
            try {stage(q.last(),{})} catch (_:Exception) {return outcome("failed")}
            val request = Json.Obj(mapOf("owner" to Json.Str(owner), "cursor" to Json.Num(cursor),
                "change" to Json.Obj(q.last().obj.orEmpty() - "original" - "after")))
            val reply = (client.command(path,request) as? Answer.Ok)?.value
            if (reply == null || session() != identity || reply["data"]?.get("owner")?.string != owner) {
                online = false
                return outcome("locked")
            }
            try { applyReply(reply,null,q.last()["patch"]?.get("attachments")?.array.orEmpty()) } catch (_: Exception) { online = false; return outcome("unknown") }
            if (reply["status"]?.string != "success" || reply["data"]?.get("ack")?.number == null) return reply
            return outcome("success", Json.Obj(mapOf("id" to Json.Str(id))))
        }
        next["queue"] = Json.Arr(q)
        try { commit(next, id.takeIf { effect == "put" }) } catch (_: Exception) { return outcome("failed") }
        if (effect=="discardFile") asset(id).delete()
        return outcome("success", Json.Obj(mapOf("id" to Json.Str(id))))
    }

    internal suspend fun accept(reply: Json, submitted: Json?) = writer.withLock { applyReply(reply,submitted) }

    private suspend fun applyReply(reply: Json, submitted: Json?, consumed:List<Json> = emptyList()) {
        val data = requireNotNull(reply["data"])
        val key = requireNotNull(data["owner"]?.string)
        val seq = requireNotNull(data["cursor"]?.number)
        val incoming = requireNotNull(data["events"]?.array)
        val lifetime = requireNotNull(data["lifetime"])
        require(key.isNotEmpty())
        if (key != owner) { require(submitted == null); restore(key) }
        require(seq >= cursor)
        val delta = data["delta"]?.bool == true
        val records = if (delta) {
            require(data["gap"]?.bool != true && seq == cursor + incoming.size)
            if(incoming.isEmpty()) store["records"]?.array.orEmpty() else {
            val current = store["records"]?.array.orEmpty().associateBy { it["id"] }.toMutableMap()
            incoming.forEachIndexed { i, event ->
                require(event["sequence"]?.number == cursor+i+1)
                val row = requireNotNull(event["record"])
                current[requireNotNull(row["id"])] = row
            }
            current.values.toList()
            }
        } else requireNotNull(data["records"]?.array)
        val next = store.toMutableMap()
        next["epoch"] = data["epoch"] ?: Json.Num(0.0)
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
                val handles=submitted["patch"]?.get("attachments")
                if (submitted["early"]?.bool==true && handles!=null) {
                    q.add(i,Json.Obj(mapOf("op" to Json.Str(UUID.randomUUID().toString()),"finish" to requireNotNull(submitted["op"]),
                        "id" to requireNotNull(id),"base" to Json.Num(rev),"epoch" to requireNotNull(next["epoch"]),
                        "patch" to Json.Obj(mapOf("attachments" to handles)))))
                } else if(handles!=null) transferState="ready"
                val j = q.indexOfFirst { it["id"] == id && it["after"] == submitted["op"] }
                // Never let a second queued edit overwrite an unseen merged field.
                if (j >= 0 && data["merged"]?.bool != true) q[j] = Json.Obj(q[j].obj.orEmpty() + ("base" to Json.Num(rev)))
            }
        }
        if(consumed.isNotEmpty() && data["ack"]?.number!=null) {
            next["drafts"] = Json.Arr(drafts.filterNot {it in consumed})
            transferState="ready"
        }
        q.removeAll { entry ->
            val batch=entry["finish"]
            batch!=null && records.none{it["id"]==entry["id"] && it["fileBatch"]==batch}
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
        if (submitted != null || !delta || incoming.isNotEmpty()) {
            // Only a single event, optionally acknowledging the same record,
            // certifies a point edit. Other outbox changes may affect order.
            val edited = incoming.singleOrNull()?.get("record")?.get("id")?.string?.takeIf { id ->
                delta && q.isEmpty() && (queue.isEmpty() || (queue.size == 1 && submitted?.get("id")?.string == id))
            }
            commit(next, edited)
        }
        val seconds = lifetime.number ?: 0.0
        onlineOnly = !lifetime.isNull && seconds == 0.0
        until = if (lifetime.isNull) 253402300799.0 else if (seconds > 0) now + seconds else now + 30
        write(grant, mapOf("owner" to Json.Str(key), "until" to Json.Num(if (onlineOnly) 0.0 else until)))
        if (session() != identity) { lock(); return }
        online = true
    }

    fun stop() { if (onlineOnly) online = false; job?.cancel(); expiry?.cancel(); job = null }
    fun lock() { stop(); grant.delete(); until = 0.0; online = false }

    private suspend fun reject(submitted: Json) = writer.withLock {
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
        if (path.isEmpty()) return
        if (!force && job?.isActive == true) return
        job?.cancel()
        scheduleExpiry(changed)
        job = scope.launch {
            var wait = false
            while (isActive && session() == identity) {
                val change = if (online && accessible) pending() else null
                if (change!=null) {
                    try {stage(change,changed)} catch (_:Exception) {
                        if (!isActive) return@launch
                        if(change["finish"]!=null && accessible && session()==identity) {
                            val failed=Json.Obj(change.obj.orEmpty()+mapOf(
                                "op" to Json.Str("failed-"+change["op"]?.string+"-"+failedFile.string),
                                "failed" to Json.Bool(true),"failedFile" to failedFile))
                            client.command(path,Json.Obj(mapOf("owner" to Json.Str(owner),"change" to failed)))
                            if(!isActive) return@launch
                        }
                        transferState="failed"
                        online=false
                        changed()
                        delay(3000)
                        continue
                    }
                }
                val request = Json.Obj(mapOf("owner" to Json.Str(owner), "cursor" to Json.Num(cursor),
                    "change" to (change?.obj?.let { Json.Obj(it - "original" - "after") } ?: Json.Null), "epoch" to (store["epoch"] ?: Json.Num(0.0)), "delta" to Json.Bool(true), "wait" to Json.Bool(wait && live && change == null)))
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
                if (online && pending() == null && !live) { if (onlineOnly) delay(10000) else return@launch }
                if (!online) delay(3000)
            }
        }
    }
}
