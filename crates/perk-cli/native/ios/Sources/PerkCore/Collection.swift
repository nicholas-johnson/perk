import Foundation

/// Small, complete snapshots. The owner file also holds the outbox, so a
/// successful local edit and its replay record cannot be separated by a crash.
@MainActor
final class LocalCollection {
    typealias Object = [String: JSON]
    let name: String, status: String, path: String
    let live: Bool
    private let home: URL
    private let grant: URL
    private let site: String
    private let identity: String
    private var owner = ""
    private var file: URL { home.appendingPathComponent(PreferenceKey.digest(site + ":" + owner)) }
    private var store = Object()
    private var online = false
    private var until = 0.0
    private var busy = false
    private var task: Task<Void,Never>?
    private var expiry: Task<Void,Never>?
    private var now: Double { Date().timeIntervalSince1970 }
    private var accessible: Bool { !owner.isEmpty && (until > now || (online && until == 0)) }
    private var queue: [JSON] { store["queue"]?.array ?? [] }
    private var cursor: Double { store["cursor"]?.number ?? 0 }
    var pending: JSON? {
        let blocked = Set(queue.filter { $0["conflict"] != nil }.compactMap { $0["id"]?.string })
        return queue.first { !blocked.contains($0["id"]?.string ?? "") }
    }

    init?(_ spec: JSON?, _ client: Client, directory: URL? = nil) {
        guard let path = spec?["path"]?.string, let name = spec?["name"]?.string,
              let status = spec?["status"]?.string, let identity = client.sessionIdentity else { return nil }
        self.path = path
        self.name = name
        self.status = status
        self.identity = identity
        live = spec?["live"]?.bool == true
        site = JSON.array([client.server,client.linkHost ?? "",client.profile ?? "",path,name].map(JSON.string)).encoded!
        home = directory ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("PerkCollections")
        grant = home.appendingPathComponent("grant-" + PreferenceKey.digest(site + identity))
        if let data = try? Data(contentsOf: grant), let g = try? JSON.parse(data),
           let key = g["owner"]?.string, let t = g["until"]?.number, t > now {
            do { try restore(key); until = t } catch { owner = "" }
        }
    }

    private func restore(_ key: String) throws {
        owner = key
        if FileManager.default.fileExists(atPath: file.path) {
            guard let saved = try JSON.parse(Data(contentsOf: file)).object, saved["owner"]?.string == key else {
                throw CocoaError(.fileReadCorruptFile)
            }
            store = saved
        } else { store = ["owner": .string(key)] }
    }

    private func write(_ value: Object, to url: URL) throws {
        try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
        let bytes = try JSONEncoder().encode(JSON.object(value))
        #if os(iOS)
        try bytes.write(to: url, options: [.atomic, .completeFileProtection])
        #else
        try bytes.write(to: url, options: .atomic)
        #endif
    }

    private func commit(_ next: Object) throws {
        try write(next, to: file)
        store = next
    }

    private func rows() -> [JSON] {
        var rows = store["records"]?.array ?? []
        for change in queue {
            guard let id = change["id"] else { continue }
            let index = rows.firstIndex { $0["id"] == id }
            guard let patch = change["patch"]?.object else {
                if let index { rows.remove(at: index) }
                continue
            }
            var row = index.flatMap { rows[$0].object } ?? [:]
            if row["deleted"]?.bool == true { row = change["original"]?.object ?? [:] }
            row.merge(patch) { _, new in new }
            row["pending"] = .bool(true)
            row["id"] = id
            row.removeValue(forKey: "deleted")
            if let index { rows[index] = .object(row) } else { rows.append(.object(row)) }
        }
        return rows.filter { $0["deleted"]?.bool != true }
    }

    func apply(to screen: inout Screen) {
        let active = accessible
        let events = active ? store["events"]?.array ?? [] : []
        let seen = store["read"]?.number ?? 0
        screen.set(name, Val(json: .array(active ? rows() : [])))
        screen.set(status, Val(json: .object([
            "locked": .bool(!active), "online": .bool(online),
            "pending": .number(active ? Double(queue.count) : 0),
            "conflicts": .array(active ? queue.filter { $0["conflict"] != nil } : []),
            "events": .array(events), "gap": .bool(active && store["gap"] == .bool(true)),
            "unread": .number(Double(events.filter { ($0["sequence"]?.number ?? 0) > seen }.count))
        ])))
    }

    func edit(_ effect: String, _ args: [JSON]) -> JSON {
        guard accessible, args.first?.string == name else { return .outcome("locked") }
        var next = store
        var q = queue
        let fields = args.last?.object
        if let id = fields?["id"], id.string?.isEmpty != false { return .outcome("invalid") }
        if effect == "delete" && args.last?.string == nil { return .outcome("invalid") }
        let id = fields?["id"]?.string ?? (effect == "resolve" && args.count > 1 ? args[1].string : args.last?.string) ?? UUID().uuidString
        let base = store["records"]?.array?.first { $0["id"]?.string == id }?["revision"] ?? .number(0)
        func change(_ id: String, _ patch: JSON, _ revision: JSON) -> JSON {
            let original = rows().first { $0["id"]?.string == id } ?? .null
            return .object(["op":.string(UUID().uuidString),"id":.string(id),"base":revision,"patch":patch,"original":original])
        }
        switch effect {
        case "put":
            guard var patch = fields else { return .outcome("invalid") }
            for key in ["id","revision","pending","deleted","conflict"] { patch.removeValue(forKey: key) }
            if patch.isEmpty { return .outcome("invalid") }
            q.append(change(id, .object(patch), base))
        case "delete": q.append(change(id, .null, base))
        case "read": next["read"] = .number(cursor); next["gap"] = .bool(false)
        case "resolve":
            guard args.count == 3, let choice = args[2].string,
                  q.contains(where: { $0["id"]?.string == id && $0["conflict"] != nil }) else { return .outcome("invalid") }
            let local = rows().first { $0["id"]?.string == id }
            q.removeAll { $0["id"]?.string == id }
            if choice == "new" || choice == "retry" {
                var patch = local?.object
                for key in ["id","revision","pending","deleted","conflict"] { patch?.removeValue(forKey:key) }
                if choice == "new" && patch == nil { return .outcome("invalid") }
                q.append(change(choice == "new" ? UUID().uuidString : id, patch.map(JSON.object) ?? .null, choice == "new" ? .number(0) : base))
            } else if choice != "server" { return .outcome("invalid") }
        case "sync": break
        default: return .outcome("invalid")
        }
        next["queue"] = .array(q)
        do { try commit(next) } catch { return .outcome("failed") }
        return .outcome("success", data: .object(["id": .string(id)]))
    }

    func accept(_ reply: JSON, submitted: JSON?) throws {
        guard let data = reply["data"], let key = data["owner"]?.string, !key.isEmpty,
              let records = data["records"]?.array, let seq = data["cursor"]?.number,
              let incoming = data["events"]?.array, let lifetime = data["lifetime"] else { throw CocoaError(.fileReadCorruptFile) }
        if owner != key {
            guard submitted == nil else { throw CocoaError(.fileReadNoPermission) }
            try restore(key)
        }
        guard seq >= cursor else { throw CocoaError(.fileReadCorruptFile) }
        var next = store
        var q = queue
        if let submitted {
            guard let i = q.firstIndex(of: submitted), var entry = submitted.object else { throw CocoaError(.fileReadCorruptFile) }
            if reply["status"]?.string == "conflict" {
                entry["conflict"] = records.first { $0["id"] == entry["id"] } ?? .null
                q[i] = .object(entry)
            } else if let rev = data["ack"]?.number {
                q.remove(at:i)
                // A merge includes changes the next local edit has never seen.
                if data["merged"]?.bool != true, let j = q.firstIndex(where: { $0["id"] == entry["id"] }), var dependent = q[j].object {
                    dependent["base"] = .number(rev)
                    q[j] = .object(dependent)
                }
            } else { throw CocoaError(.fileReadCorruptFile) }
        }
        var events = store["events"]?.array ?? []
        if data["gap"]?.bool == true { next["gap"] = .bool(true); events = [] }
        for event in incoming where (event["sequence"]?.number ?? 0) > (events.last?["sequence"]?.number ?? 0) { events.append(event) }
        next["queue"] = .array(q)
        if let limit = data["retain"]?.number, let count = Int(exactly: limit), count >= 0, events.count > count {
            events.removeFirst(events.count - count)
        }
        next["events"] = .array(events)
        next["cursor"] = .number(seq)
        next["records"] = .array(records)
        try commit(next)
        until = lifetime.isNull ? 253402300799 : (lifetime.number ?? 0) > 0 ? now + (lifetime.number ?? 0) : 0
        try write(["owner":.string(key),"until":.number(until)], to:grant)
        online = true
    }

    func stop() { task?.cancel(); expiry?.cancel(); task = nil; busy = false }
    func lock() { stop(); try? FileManager.default.removeItem(at:grant); until = 0; online = false }

    private func reject(_ submitted: JSON?) throws {
        guard let submitted, var entry = submitted.object, let i = queue.firstIndex(of: submitted) else { return }
        var q = queue, next = store
        entry["conflict"] = store["records"]?.array?.first { $0["id"] == entry["id"] } ?? .null
        entry["rejected"] = .bool(true)
        q[i] = .object(entry)
        next["queue"] = .array(q)
        try commit(next)
    }

    private func scheduleExpiry(_ changed: @escaping () -> Void) {
        expiry?.cancel()
        if until > now && until < 253402300799 {
            let remaining = until - now
            expiry = Task { [weak self] in
                try? await Task.sleep(for: .seconds(remaining))
                if !Task.isCancelled { self?.online = false; changed() }
            }
        }
    }

    func connect(_ client: Client, force: Bool = false,
                 blocked: @escaping (Failure) -> Void, changed: @escaping () -> Void) {
        guard !busy || force else { return }
        task?.cancel()
        busy = true
        scheduleExpiry(changed)
        task = Task { [weak self] in
            var wait = false
            while !Task.isCancelled, let self, client.sessionIdentity == identity {
                let submitted = online && accessible ? pending : nil
                var change = submitted?.object
                change?.removeValue(forKey: "original")
                let request: JSON = .object(["owner":.string(owner),"cursor":.number(cursor),
                    "change":change.map(JSON.object) ?? .null,"wait":.bool(wait && live && submitted == nil)])
                let result = await client.command(path, body: request)
                if Task.isCancelled { return }
                if case .failure(let failure) = result {
                    switch failure {
                    case .unauthorized, .updateRequired:
                        lock()
                        blocked(failure)
                        return
                    default: break
                    }
                }
                guard client.sessionIdentity == identity else { lock(); changed(); return }
                var delay = 0.0
                switch result {
                case .success(let reply) where ["success","conflict"].contains(reply["status"]?.string):
                    do { try accept(reply, submitted: submitted); wait = true }
                    catch { online = false; delay = 3 }
                case .success(let reply) where submitted != nil && ["failed", "invalid"].contains(reply["status"]?.string):
                    do { try reject(submitted) } catch { online = false; delay = 3 }
                case .success(let reply) where reply["status"]?.string == "denied":
                    lock(); changed(); return
                default: online = false; delay = 3
                }
                changed()
                scheduleExpiry(changed)
                if delay == 0 && pending == nil && !live { busy = false; return }
                if delay > 0 { try? await Task.sleep(for: .seconds(delay)) }
            }
        }
    }
}
