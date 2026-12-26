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
  private var version = ListVersion()
  private var online = false
  private var onlineOnly = false
  private var early = false
  private var failedFile: JSON = .null
  private var progress = 0.0
  private var transferState = "idle"
  private var pausedFiles: Set<String> { Set(store["paused"]?.array?.compactMap(\.string) ?? []) }
  private var drafts: [JSON] { store["drafts"]?.array ?? [] }
  private func asset(_ id: String) -> URL {
    home.appendingPathComponent(PreferenceKey.digest(site + ":" + owner + ":" + id) + ".blob")
  }
  func attachment(_ id: String) async -> Data? {
    guard accessible, drafts.contains(.string(id)) || rows().contains(where: {
      $0["attachments"]?.array?.contains(.string(id)) == true
    }) else { return nil }
    let url = asset(id)
    let data = await Task.detached(priority: .utility) { try? Data(contentsOf: url) }.value
    guard accessible, asset(id) == url else { return nil }
    return data
  }

  func capture(_ bytes: Data) async -> String? {
    await acquire()
    defer { release() }
    guard accessible, !bytes.isEmpty, bytes.count <= 16_777_216 else { return nil }
    let id = UUID().uuidString
    let directory = home
    let url = asset(id)
    do {
      try await Task.detached(priority: .utility) {
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        #if os(iOS)
          try bytes.write(to: url, options: [.atomic, .completeFileProtection])
        #else
          try bytes.write(to: url, options: .atomic)
        #endif
      }.value
      guard accessible else { throw CancellationError() }
      var next = store
      next["drafts"] = .array(drafts + [.string(id)])
      try await commit(next)
      return id
    } catch {
      try? FileManager.default.removeItem(at: url)
      return nil
    }
  }

  var hasTransfer: Bool {
    !path.isEmpty && !onlineOnly && accessible
      && pending?["patch"]?["attachments"]?.array?.isEmpty == false
  }
  private func stage(_ op: JSON, changed: () -> Void) async throws {
    guard op["early"]?.bool != true, let files = op["patch"]?["attachments"]?.array, !files.isEmpty
    else { return }
    transferState = "uploading"
    progress = 0
    for (index, item) in files.enumerated() {
      failedFile = item
      guard let id = item.string else { throw CocoaError(.fileReadCorruptFile) }
      let url = asset(id)
      let bytes = try await Task.detached(priority: .utility) {
        try Data(contentsOf: url, options: .mappedIfSafe)
      }.value
      var offset = 0
      while offset < bytes.count {
        try Task.checkCancellation()
        guard accessible, online, client.sessionIdentity == identity else {
          throw CancellationError()
        }
        let end = min(offset + 32768, bytes.count)
        let request: JSON = .object([
          "owner": .string(owner),
          "upload": .object([
            "id": item, "size": .number(Double(bytes.count)), "offset": .number(Double(offset)),
            "bytes": .string(bytes[offset..<end].base64EncodedString()),
          ]),
        ])
        guard case .success(let reply) = await client.command(path, body: request),
          let n = reply["data"]?["offset"]?.number, let next = Int(exactly: n), next > offset,
          next <= bytes.count
        else { throw CocoaError(.fileWriteUnknown) }
        offset = next
        let value = (Double(index) + Double(offset) / Double(bytes.count)) / Double(files.count)
        if value - progress >= 0.05 || value == 1 {
          progress = value
          changed()
        }
      }
    }
    failedFile = .null
    transferState = "publishing"
  }

  private let client: Client
  private var waiters: [CheckedContinuation<Void, Never>] = []
  private var writing = false
  private func acquire() async {
    if writing { await withCheckedContinuation { waiters.append($0) } } else { writing = true }
  }
  private func release() {
    if waiters.isEmpty { writing = false } else { waiters.removeFirst().resume() }
  }
  private var until = 0.0
  private var busy = false
  private var task: Task<Void, Never>?
  private var expiry: Task<Void, Never>?
  private var now: Double { Date().timeIntervalSince1970 }
  private var accessible: Bool {
    !owner.isEmpty && until > now && (!onlineOnly || online)
      && (path.isEmpty || client.sessionIdentity == identity)
  }
  private var queue: [JSON] { store["queue"]?.array ?? [] }
  private var cursor: Double { store["cursor"]?.number ?? 0 }
  var pending: JSON? {
    let blocked = Set(queue.filter { $0["conflict"] != nil }.compactMap { $0["id"]?.string })
    let paused = pausedFiles
    return queue.first {
      !paused.contains($0["id"]?.string ?? "") && !blocked.contains($0["id"]?.string ?? "")
    }
  }

  init?(_ spec: JSON?, _ client: Client, directory: URL? = nil) {
    guard let path = spec?["path"]?.string, let name = spec?["name"]?.string,
      let status = spec?["status"]?.string,
      let identity = path.isEmpty ? "local" : client.sessionIdentity
    else { return nil }
    self.client = client
    early = spec?["publication"]?.string == "early"
    self.path = path
    self.name = name
    self.status = status
    self.identity = identity
    live = spec?["live"]?.bool == true
    site = JSON.array(
      [
        client.server, client.linkHost ?? "", client.profile ?? "", path,
        spec?["id"]?.string ?? name,
      ].map(JSON.string)
    ).encoded!
    home =
      directory
      ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
      .appendingPathComponent("PerkCollections")
    grant = home.appendingPathComponent("grant-" + PreferenceKey.digest(site + identity))
    if path.isEmpty {
      do {
        try restore("local")
        until = 253_402_300_799
      } catch { return nil }
    } else if let data = try? Data(contentsOf: grant), let g = try? JSON.parse(data),
      let key = g["owner"]?.string, let t = g["until"]?.number, t > now
    {
      do {
        try restore(key)
        until = t
      } catch { owner = "" }
    }
  }

  private func restore(_ key: String) throws {
    version = ListVersion()
    owner = key
    if FileManager.default.fileExists(atPath: file.path) {
      guard let saved = try JSON.parse(Data(contentsOf: file)).object, saved["owner"]?.string == key
      else {
        throw CocoaError(.fileReadCorruptFile)
      }
      store = saved
    } else {
      store = ["owner": .string(key)]
    }
  }

  private func write(_ value: Object, to url: URL) async throws {
    let home = home
    try await Task.detached(priority: .utility) {
      try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
      let bytes = try JSONEncoder().encode(JSON.object(value))
      #if os(iOS)
        try bytes.write(to: url, options: [.atomic, .completeFileProtection])
      #else
        try bytes.write(to: url, options: .atomic)
      #endif
    }.value
  }

  private func commit(_ value: Object, edited: String? = nil) async throws {
    var next = value
    next["format"] = .number(19)
    try await write(next, to: file)
    store = next
    version = version.editing(edited)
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
      row["pendingOp"] = change["op"]
      row["revision"] = row["revision"] ?? .number(0)
      row["id"] = id
      row.removeValue(forKey: "deleted")
      if let index { rows[index] = .object(row) } else { rows.append(.object(row)) }
    }
    return rows.filter { $0["deleted"]?.bool != true }
  }

  private func query(_ options: JSON) -> [JSON] {
    var result = rows()
    if let field = options["field"]?.string {
      result = result.filter { $0[field] == options["equals"] }
    }
    if let key = options["sort"]?.string {
      result.sort { a, b in
        let l = Val(json: a[key] ?? .null)
        let r = Val(json: b[key] ?? .null)
        if case let .num(x) = l, case let .num(y) = r { return x < y }
        return l.text < r.text
      }
    }
    if options["descending"]?.bool == true {
      result.reverse()
      if options["sort"]?.string == "revision" {
        result =
          result.filter { $0["pending"]?.bool == true }
          + result.filter { $0["pending"]?.bool != true }
      }
    }
    let start = max(0, Int(exactly: options["offset"]?.number ?? 0) ?? 0)
    let count = max(0, Int(exactly: options["limit"]?.number ?? Double(result.count)) ?? 0)
    return Array(result.dropFirst(start).prefix(count))
  }

  func apply(to screen: inout Screen, binding: JSON? = nil) {
    let name = binding?["name"]?.string ?? self.name
    let status = binding?["status"]?.string ?? self.status
    let active = accessible
    let events = active ? store["events"]?.array ?? [] : []
    let seen = store["read"]?.number ?? 0
    if active, let key = binding?["query"]?.string, var opts = screen.state[key]?.json.object {
      for n in ["limit", "offset", "equalsState"] {
        if let ref = opts[n]?.string {
          opts[n == "equalsState" ? "equals" : n] = screen.state[ref]?.json
        }
      }
      screen.set(name, Val(json: .array(query(.object(opts)))))
    } else {
      screen.set(name, Val(json: .array(active ? rows() : [])), version: active && binding?["query"]?.string == nil ? version : nil)
    }
    screen.set(
      status,
      Val(
        json: .object([
          "locked": .bool(!active), "online": .bool(online),
          "files": .array(active ? drafts : []),
          "transfer": .string(active ? transferState : "idle"),
          "progress": .number(active ? progress : 0),
          "pending": .number(active ? Double(queue.count) : 0),
          "conflicts": .array(active ? queue.filter { $0["conflict"] != nil } : []),
          "events": .array(events), "gap": .bool(active && store["gap"] == .bool(true)),
          "unread": .number(Double(events.filter { ($0["sequence"]?.number ?? 0) > seen }.count)),
        ])))
  }

  func edit(_ effect: String, _ args: [JSON]) async -> JSON {
    await acquire()
    defer { release() }
    guard accessible, args.first?.string == name else { return .outcome("locked") }
    if effect == "query" {
      return .outcome("success", data: .array(query(args.last ?? .null)))
    }
    var next = store
    var q = queue
    let fields = args.last?.object
    if let id = fields?["id"], id.string?.isEmpty != false { return .outcome("invalid") }
    let id = fields?["id"]?.string ?? args.dropFirst().first?.string ?? UUID().uuidString
    let reserved = [
      "fileStatus", "fileBatch", "failedFile", "id", "revision", "pendingOp", "pending", "deleted",
      "conflict",
    ]
    func change(_ id: String, _ patch: JSON, _ revision: JSON, after: JSON? = nil) -> JSON {
      let original = rows().first { $0["id"]?.string == id } ?? .null
      var value: Object = [
        "op": .string(UUID().uuidString), "id": .string(id), "base": revision, "patch": patch,
        "original": original,
      ]
      if let after, after.string != nil { value["after"] = after }
      if early && !onlineOnly && patch["attachments"]?.array?.isEmpty == false {
        value["early"] = .bool(true)
      }
      value["epoch"] = store["epoch"] ?? .number(0)
      return .object(value)
    }
    switch effect {
    case "discardFile":
      guard drafts.contains(.string(id)),
        !queue.contains(where: { $0["patch"]?["attachments"]?.array?.contains(.string(id)) == true }
        ),
        !rows().contains(where: { $0["attachments"]?.array?.contains(.string(id)) == true })
      else { return .outcome("invalid") }
      next["drafts"] = .array(drafts.filter { $0.string != id })
    case "cancelTransfer", "retryTransfer":
      var paused = pausedFiles
      if effect == "cancelTransfer" {
        paused.insert(id)
        transferState = "cancelled"
      } else {
        paused.remove(id)
        transferState = "queued"
      }
      next["paused"] = .array(paused.map(JSON.string))
    case "put":
      guard var patch = fields else { return .outcome("invalid") }
      if let handles = patch["attachments"]?.array {
        guard handles.allSatisfy({ drafts.contains($0) }) else { return .outcome("invalid") }
        next["drafts"] = .array(drafts.filter { !handles.contains($0) })
      }
      let base = patch["revision"] ?? .number(0)
      guard base.number != nil else { return .outcome("invalid") }
      for key in reserved { patch.removeValue(forKey: key) }
      guard !patch.isEmpty else { return .outcome("invalid") }
      q.append(change(id, .object(patch), base, after: fields?["pendingOp"]))
    case "delete":
      guard args.count >= 3, args[1].string != nil, args[2].number != nil else {
        return .outcome("invalid")
      }
      q.append(change(id, .null, args[2], after: args.count > 3 ? args[3] : nil))
    case "read":
      next["read"] = .number(cursor)
      next["gap"] = .bool(false)
    case "resolve":
      guard args.count == 3, let choice = args[2].string,
        let i = q.firstIndex(where: { $0["op"] == args[1] && $0["conflict"] != nil }),
        let record = q[i]["id"]?.string, let patch = q[i]["patch"]
      else { return .outcome("invalid") }
      let reviewed = q[i]
      if choice == "retry" {
        guard let version = reviewed["conflict"]?["revision"], version.number != nil,
          reviewed["conflict"]?["deleted"]?.bool != true
        else { return .outcome("invalid") }
        var retry = change(record, patch, version).object!
        retry["reviewed"] = .bool(true)
        q[i] = .object(retry)
      } else if choice == "new", let values = patch.object {
        var copy = reviewed["original"]?.object ?? [:]
        copy.merge(values) { _, new in new }
        for key in reserved { copy.removeValue(forKey: key) }
        q[i] = change(UUID().uuidString, .object(copy), .number(0))
      } else if choice == "server" {
        q.remove(at: i)
      } else {
        return .outcome("invalid")
      }
    case "sync": break
    default: return .outcome("invalid")
    }
    if path.isEmpty, let operation = q.last {
      var records = rows()
      let index = records.firstIndex { $0["id"] == operation["id"] }
      let revision = index.flatMap { records[$0]["revision"] } ?? .number(0)
      guard operation["base"] == revision else { return .outcome("conflict") }
      if let patch = operation["patch"]?.object {
        var row = index.flatMap { records[$0].object } ?? [:]
        row.merge(patch) { _, new in new }
        row["id"] = .string(id)
        row["revision"] = .number(cursor + 1)
        if let index { records[index] = .object(row) } else { records.append(.object(row)) }
      } else if let index {
        records.remove(at: index)
      }
      next["records"] = .array(records)
      next["cursor"] = .number(cursor + 1)
      q = []
    } else if onlineOnly, ["put", "delete"].contains(effect), var op = q.last?.object {
      do { try await stage(.object(op), changed: {}) } catch { return .outcome("failed") }
      op.removeValue(forKey: "original")
      op.removeValue(forKey: "after")
      let request: JSON = .object([
        "owner": .string(owner), "cursor": .number(cursor), "change": .object(op),
      ])
      guard case .success(let reply) = await client.command(path, body: request),
        client.sessionIdentity == identity, reply["data"]?["owner"]?.string == owner
      else {
        online = false
        return .outcome("locked")
      }
      do {
        try await applyReply(
          reply, submitted: nil, consumed: op["patch"]?["attachments"]?.array ?? [])
      } catch {
        online = false
        return .outcome("unknown")
      }
      if reply["status"]?.string != "success" || reply["data"]?["ack"]?.number == nil {
        return reply
      }
      return .outcome("success", data: .object(["id": .string(id)]))
    }
    next["queue"] = .array(q)
    do { try await commit(next, edited: effect == "put" ? id : nil) } catch { return .outcome("failed") }
    if effect == "discardFile" { try? FileManager.default.removeItem(at: asset(id)) }
    return .outcome("success", data: .object(["id": .string(id)]))
  }

  func accept(_ reply: JSON, submitted: JSON?) async throws {
    await acquire()
    defer { release() }
    try Task.checkCancellation()
    try await applyReply(reply, submitted: submitted)
  }

  private func applyReply(_ reply: JSON, submitted: JSON?, consumed: [JSON] = []) async throws {
    guard let data = reply["data"], let key = data["owner"]?.string, !key.isEmpty,
      let seq = data["cursor"]?.number,
      let incoming = data["events"]?.array, let lifetime = data["lifetime"]
    else { throw CocoaError(.fileReadCorruptFile) }
    if owner != key {
      guard submitted == nil else { throw CocoaError(.fileReadNoPermission) }
      try restore(key)
    }
    guard seq >= cursor else { throw CocoaError(.fileReadCorruptFile) }
    var records: [JSON]
    if data["delta"]?.bool == true {
      guard key == owner, seq == cursor + Double(incoming.count), data["gap"]?.bool != true else {
        throw CocoaError(.fileReadCorruptFile)
      }
      records = store["records"]?.array ?? []
      if !incoming.isEmpty {
        var indices = [String: Int]()
        for (i, row) in records.enumerated() { if let id = row["id"]?.string { indices[id] = i } }
        for (i, event) in incoming.enumerated() {
          guard event["sequence"]?.number == cursor + Double(i) + 1, let row = event["record"],
            let id = row["id"]?.string
          else { throw CocoaError(.fileReadCorruptFile) }
          if let j = indices[id] {
            records[j] = row
          } else {
            indices[id] = records.count
            records.append(row)
          }
        }
      }
    } else if let snapshot = data["records"]?.array {
      records = snapshot
    } else {
      throw CocoaError(.fileReadCorruptFile)
    }
    var next = store
    next["epoch"] = data["epoch"] ?? .number(0)
    var q = queue
    if let submitted {
      guard let i = q.firstIndex(of: submitted), var entry = submitted.object else {
        throw CocoaError(.fileReadCorruptFile)
      }
      if reply["status"]?.string == "conflict" {
        entry["conflict"] = records.first { $0["id"] == entry["id"] } ?? .null
        q[i] = .object(entry)
      } else if let rev = data["ack"]?.number {
        q.remove(at: i)
        if entry["early"]?.bool == true, let handles = entry["patch"]?["attachments"] {
          q.insert(
            .object([
              "op": .string(UUID().uuidString), "finish": entry["op"]!,
              "id": entry["id"]!, "base": .number(rev), "epoch": next["epoch"]!,
              "patch": .object(["attachments": handles]),
            ]), at: i)
        } else if entry["patch"]?["attachments"] != nil {
          transferState = "ready"
        }
        // A merge includes changes the next local edit has never seen.
        if data["merged"]?.bool != true,
          let j = q.firstIndex(where: { $0["id"] == entry["id"] && $0["after"] == entry["op"] }),
          var dependent = q[j].object
        {
          dependent["base"] = .number(rev)
          q[j] = .object(dependent)
        }
      } else {
        throw CocoaError(.fileReadCorruptFile)
      }
    }
    if !consumed.isEmpty && data["ack"]?.number != nil {
      next["drafts"] = .array(drafts.filter { !consumed.contains($0) })
      transferState = "ready"
    }
    q.removeAll { entry in
      guard let batch = entry["finish"] else { return false }
      return !records.contains { $0["id"] == entry["id"] && $0["fileBatch"] == batch }
    }
    var events = store["events"]?.array ?? []
    if data["gap"]?.bool == true {
      next["gap"] = .bool(true)
      events = []
    }
    for event in incoming
    where (event["sequence"]?.number ?? 0) > (events.last?["sequence"]?.number ?? 0) {
      events.append(event)
    }
    next["queue"] = .array(q)
    if let limit = data["retain"]?.number, let count = Int(exactly: limit), count >= 0,
      events.count > count
    {
      events.removeFirst(events.count - count)
    }
    next["events"] = .array(events)
    next["cursor"] = .number(seq)
    next["records"] = .array(records)
    if submitted != nil || data["delta"]?.bool != true || !incoming.isEmpty {
      // A single server event and an acknowledgement of the same record
      // can share the local edit path. Other outbox changes may affect order.
      var edited: String?
      if data["delta"]?.bool == true, incoming.count == 1,
         let id = incoming[0]["record"]?["id"]?.string, q.isEmpty,
         queue.isEmpty || (queue.count == 1 && submitted?["id"]?.string == id) {
        edited = id
      }
      try await commit(next, edited: edited)
    }
    onlineOnly = lifetime.number == 0
    until =
      lifetime.isNull
      ? 253_402_300_799 : (lifetime.number ?? 0) > 0 ? now + (lifetime.number ?? 0) : now + 30
    try await write(["owner": .string(key), "until": .number(onlineOnly ? 0 : until)], to: grant)
    guard client.sessionIdentity == identity else {
      lock()
      return
    }
    online = true
  }

  func stop() {
    if onlineOnly { online = false }
    task?.cancel()
    expiry?.cancel()
    task = nil
    busy = false
  }
  func lock() {
    stop()
    try? FileManager.default.removeItem(at: grant)
    until = 0
    online = false
  }

  private func reject(_ submitted: JSON?) async throws {
    await acquire()
    defer { release() }
    guard let submitted, var entry = submitted.object, let i = queue.firstIndex(of: submitted)
    else { return }
    var q = queue
    var next = store
    entry["conflict"] = store["records"]?.array?.first { $0["id"] == entry["id"] } ?? .null
    entry["rejected"] = .bool(true)
    q[i] = .object(entry)
    next["queue"] = .array(q)
    try await commit(next)
  }

  private func scheduleExpiry(_ changed: @escaping () -> Void) {
    expiry?.cancel()
    if until > now && until < 253_402_300_799 {
      let remaining = until - now
      expiry = Task { [weak self] in
        try? await Task.sleep(for: .seconds(remaining))
        if !Task.isCancelled {
          self?.online = false
          changed()
        }
      }
    }
  }

  func connect(
    _ client: Client, force: Bool = false,
    blocked: @escaping (Failure) -> Void, changed: @escaping () -> Void
  ) {
    guard !path.isEmpty else { return }
    guard !busy || force else { return }
    task?.cancel()
    busy = true
    scheduleExpiry(changed)
    task = Task { [weak self] in
      var wait = false
      while !Task.isCancelled, let self, client.sessionIdentity == identity {
        let submitted = online && accessible ? pending : nil
        if let submitted {
          do { try await stage(submitted, changed: changed) } catch {
            if Task.isCancelled { return }
            if submitted["finish"] != nil, var failure = submitted.object, accessible,
              client.sessionIdentity == identity
            {
              failure["op"] = .string(
                "failed-" + (submitted["op"]?.string ?? "") + "-" + (failedFile.string ?? ""))
              failure["failed"] = .bool(true)
              failure["failedFile"] = failedFile
              _ = await client.command(
                path, body: .object(["owner": .string(owner), "change": .object(failure)]))
              if Task.isCancelled { return }
            }
            transferState = "failed"
            online = false
            changed()
            try? await Task.sleep(for: .seconds(3))
            continue
          }
        }
        var change = submitted?.object
        change?.removeValue(forKey: "original")
        change?.removeValue(forKey: "after")
        let request: JSON = .object([
          "owner": .string(owner), "cursor": .number(cursor),
          "change": change.map(JSON.object) ?? .null, "epoch": store["epoch"] ?? .number(0),
          "delta": .bool(true), "wait": .bool(wait && live && submitted == nil),
        ])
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
        guard client.sessionIdentity == identity else {
          lock()
          changed()
          return
        }
        var delay = 0.0
        switch result {
        case .success(let reply) where ["success", "conflict"].contains(reply["status"]?.string):
          do {
            try await accept(reply, submitted: submitted)
            wait = true
          } catch {
            online = false
            delay = 3
          }
        case .success(let reply)
        where submitted != nil && ["failed", "invalid"].contains(reply["status"]?.string):
          do { try await reject(submitted) } catch {
            online = false
            delay = 3
          }
        case .success(let reply) where reply["status"]?.string == "denied":
          lock()
          changed()
          return
        default:
          online = false
          delay = 3
        }
        changed()
        scheduleExpiry(changed)
        if delay == 0 && pending == nil && !live {
          if onlineOnly {
            delay = 10
          } else {
            busy = false
            return
          }
        }
        if delay > 0 { try? await Task.sleep(for: .seconds(delay)) }
      }
    }
  }
}
