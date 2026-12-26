import CryptoKit
import Foundation

/// Only a write explicitly marked retryable survives a process restart.
/// The previous request may finish after a newer edit, including a move
/// backwards. Acknowledgements therefore compare write IDs, never values.
struct PreferenceRecord: Codable {
    var local: String
    var pending: String?
    var active: String?
    var retryable: Bool
    /// A permanent failure or exhausted retry budget requires a fresh edit
    /// or an explicit retry, including after the app restarts.
    var manualOnly: Bool?

    mutating func edit(_ value: String, id: String?) {
        local = value
        pending = id
        manualOnly = nil
    }

    mutating func begin() -> String? {
        guard active == nil else { return nil }
        active = pending
        return active
    }

    mutating func finish(_ id: String, success: Bool) {
        guard active == id else { return }
        active = nil
        if pending == id && (success || !retryable) { pending = nil }
    }

    mutating func restart() {
        active = nil
        if !retryable { pending = nil }
    }
}

struct PreferenceKey: Hashable {
    let server: String
    let account: String
    let scope: String
    let name: String
    let action: String?
    let retryable: Bool

    static func digest(_ text: String) -> String {
        SHA256.hash(data: Data(text.utf8)).map { String(format: "%02x", $0) }.joined()
    }

    static func account(_ client: Client) -> String {
        let account = client.tokens.token.flatMap { $0.isEmpty ? nil : digest($0) } ?? "guest"
        let site = client.linkHost.map { digest(account + ":" + $0) } ?? account
        return client.profile.map { digest(site + ":profile:" + $0) } ?? site
    }

    var storage: String {
        let parts = [server, account, scope, name, action ?? "", retryable ? "1" : "0"]
        return "perk.preference." + Self.digest(parts.map { "\($0.utf8.count):" + $0 }.joined())
    }
}

@MainActor
final class Preferences {
    private let defaults: UserDefaults
    private var records: [PreferenceKey: PreferenceRecord] = [:]
    private var tasks: [PreferenceKey: Task<Void, Never>] = [:]
    private var acknowledgements: [PreferenceKey: (String) -> Void] = [:]
    private var listeners: [PreferenceKey: (String) -> Void] = [:]
    private var attempts: [PreferenceKey: Int] = [:]
    private var generations: [PreferenceKey: UUID] = [:]
    private weak var client: Client?

    init(_ client: Client, defaults: UserDefaults = .standard) {
        self.client = client
        self.defaults = defaults
    }

    func load(_ key: PreferenceKey, initial: String, status: @escaping (String) -> Void, saved: ((String) -> Void)? = nil) -> String {
        acknowledgements[key] = saved
        listeners[key] = status
        generations[key] = UUID()
        if let record = records[key] {
            if record.manualOnly == true { notify(key, "failed") }
            else if record.pending != nil && tasks[key] == nil && attempts[key, default: 0] < 4 { schedule(key) }
            return record.local
        }
        let saved = defaults.data(forKey: key.storage).flatMap { try? JSONDecoder().decode(PreferenceRecord.self, from: $0) }
        var record = saved ?? PreferenceRecord(local: initial, retryable: key.retryable)
        record.restart()
        records[key] = record
        if record.manualOnly == true {
            attempts[key] = 4
            notify(key, "failed")
        } else if record.pending != nil {
            schedule(key)
        }
        return record.local
    }

    private func save(_ key: PreferenceKey) {
        guard var record = records[key] else { return }
        record.restart()
        defaults.set(try? JSONEncoder().encode(record), forKey: key.storage)
    }

    func edit(_ key: PreferenceKey, value: String) {
        guard let previous = records[key]?.local, !sameText(previous, value) else { return }
        generations[key] = UUID()
        records[key]?.edit(value, id: key.action == nil ? nil : UUID().uuidString)
        save(key)
        attempts[key] = 0
        if key.action == nil {
            notify(key, "saved")
        } else {
            notify(key, "queued")
            schedule(key)
        }
    }

    func retry(_ key: PreferenceKey) {
        guard key.retryable, records[key]?.pending != nil else { return }
        attempts[key] = 0
        generations[key] = UUID()
        records[key]?.manualOnly = nil
        save(key)
        schedule(key, delay: .zero)
    }

    // Retryable writes remain on disk under their original host until it reopens.
    var hasPendingOnce: Bool {
        records.contains { !$0.key.retryable && $0.value.pending != nil }
    }

    func flush() {
        for key in records.keys where listeners[key] != nil && records[key]?.pending != nil && attempts[key, default: 0] < 4 {
            schedule(key, delay: .zero)
        }
    }

    func suspend(_ key: PreferenceKey) {
        tasks.removeValue(forKey: key)?.cancel()
        records[key]?.restart()
        listeners.removeValue(forKey: key)
        acknowledgements[key] = nil
        generations[key] = nil
    }

    func identityChanged() {
        guard let client else { return }
        let current = PreferenceKey.account(client)
        for key in records.keys.filter({ $0.account != current }) {
            tasks.removeValue(forKey: key)?.cancel()
            records.removeValue(forKey: key)
            listeners.removeValue(forKey: key)
            acknowledgements[key] = nil
            generations[key] = nil
            attempts.removeValue(forKey: key)
        }
    }

    private func notify(_ key: PreferenceKey, _ status: String, acknowledged: String? = nil) {
        // Re-resolving a screen during its own rebuild would lose the edit.
        guard listeners[key] != nil else { return }
        let generation = UUID()
        generations[key] = generation
        Task { [weak self] in
            guard let self, self.generations[key] == generation else { return }
            if let acknowledged { self.acknowledgements[key]?(acknowledged) }
            guard self.generations[key] == generation else { return }
            self.listeners[key]?(status)
        }
    }

    private func schedule(_ key: PreferenceKey, delay: Duration = .milliseconds(800)) {
        guard records[key]?.active == nil else { return }
        tasks[key]?.cancel()
        tasks[key] = Task { [weak self] in
            try? await Task.sleep(for: delay)
            guard !Task.isCancelled else { return }
            await self?.send(key)
        }
    }

    private func send(_ key: PreferenceKey) async {
        guard let client, let action = key.action, PreferenceKey.account(client) == key.account,
              let value = records[key]?.local, let id = records[key]?.begin() else { return }
        notify(key, "saving")
        let result = await client.savePreference(action: action, fields: [
            Field("key", key.name), Field("value", value), Field("write_id", id), Field("scope", key.scope),
        ])
        guard !Task.isCancelled, PreferenceKey.account(client) == key.account, records[key]?.active == id else { return }
        tasks[key] = nil
        records[key]?.finish(id, success: result == .success)
        if let newer = records[key]?.pending, newer != id {
            schedule(key)
        } else if result == .success {
            notify(key, "saved", acknowledged: value)
        } else if result == .transient && key.retryable && attempts[key, default: 0] < 3 {
            attempts[key, default: 0] += 1
            notify(key, "retrying")
            schedule(key, delay: .seconds(1 << attempts[key, default: 0]))
        } else {
            attempts[key] = 4
            records[key]?.manualOnly = key.retryable ? true : nil
            notify(key, "failed")
        }
        save(key)
    }
}

extension ScreenSession {
    struct Binding {
        var key: PreferenceKey
        var value: String
        var retry: String?
    }

    /// Resolve hidden bindings before the first visible frame. A scope change
    /// starts from the original default, never the previous profile's value.
    func reconcile(_ tree: [ResolvedNode], client: Client) -> [(String, String)] {
        guard let preferences = app?.preferences else { return [] }
        var current: [String: Binding] = [:]
        var changes: [(String, String)] = []
        func walk(_ nodes: [ResolvedNode]) {
            for node in nodes {
                guard case .widget(let w) = node else { continue }
                guard w.widget == "Preference" else { if w.listRows == nil { walk(w.children) }; continue }
                guard let name = w.attr("key"), !name.isEmpty else { continue }
                let key = PreferenceKey(server: client.server, account: PreferenceKey.account(client),
                                        scope: w.attr("scope") ?? "", name: name,
                                        action: w.attr("action"), retryable: w.has("retryable"))
                let value = w.attr("value") ?? ""
                let retry = w.attr("retry")
                let old = preferenceBindings[w.id]
                let initial = preferenceDefaults[w.id] ?? value
                preferenceDefaults[w.id] = initial
                var binding = Binding(key: key, value: value, retry: retry)
                if old?.key != key {
                    if let previous = old?.key, previous.scope != key.scope || previous.account != key.account {
                        preferences.suspend(previous)
                    }
                    let restored = preferences.load(key, initial: initial, status: { [weak self] status in
                        guard let self, self.preferenceBindings[w.id]?.key == key else { return }
                        self.send(id: w.id, event: "status", value: status)
                    }, saved: { [weak self] value in
                        guard let self, self.preferenceBindings[w.id]?.key == key else { return }
                        self.send(id: w.id, event: "saved", value: value)
                    })
                    if !sameText(restored, value) {
                        changes.append((w.id, restored))
                        binding.value = restored
                    }
                } else {
                    if let previous = old?.value, !sameText(previous, value) { preferences.edit(key, value: value) }
                    if old?.retry != retry { preferences.retry(key) }
                }
                current[w.id] = binding
            }
        }
        walk(tree)
        var removed = false
        for (id, old) in preferenceBindings where current[id]?.key != old.key {
            if !old.key.scope.isEmpty || old.key.account != "guest" { preferences.suspend(old.key) }
            removed = true
        }
        if removed { preferences.flush() }
        preferenceBindings = current
        return changes
    }
}
