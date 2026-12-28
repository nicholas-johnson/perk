import Foundation

/// Registered by the generated host. A binding owns the subscription, never a view.
@MainActor public protocol ServiceBinding: AnyObject {
    func refresh(_ request: ResolvedWidget, active: Bool, emit: @escaping @MainActor (String, String) -> Void)
    func dispatch(_ command: JSON) async -> JSON
    func close()
}

/// Services can share a backing store at application, profile or screen scope.
@MainActor public final class ServiceStore {
    private var objects: [String: AnyObject] = [:]
    private var cleanups: [() -> Void] = []
    public func get<T: AnyObject>(_ key: String, create: () -> T, dispose: @escaping (T) -> Void = { _ in }) -> T {
        if let value = objects[key] as? T { return value }
        let value = create()
        objects[key] = value
        cleanups.append { dispose(value) }
        return value
    }
    func reset() {
        let previous = cleanups
        cleanups.removeAll()
        objects.removeAll()
        previous.forEach { $0() }
    }
}

@MainActor final class ServiceRegistry {
    private final class Entry {
        let binding: ServiceBinding?
        var request: ResolvedWidget
        var active: Bool
        init(_ binding: ServiceBinding?, _ request: ResolvedWidget, _ active: Bool) {
            self.binding = binding
            self.request = request
            self.active = active
        }
    }
    private var entries: [String: Entry] = [:]
    private var epoch: UInt64?
    private var token: String?
    private var profile: String?

    func update(_ requests: [ResolvedWidget], session: ScreenSession, app: AppModel, active: Bool) {
        if epoch != app.client.generation || token != app.client.tokens.token || profile != app.client.profile {
            close()
            epoch = app.client.generation
            token = app.client.tokens.token
            profile = app.client.profile
        }
        let ids = Set(requests.map(\.id))
        for id in entries.keys where !ids.contains(id) { entries.removeValue(forKey: id)?.binding?.close() }
        for request in requests where request.widget != "Appearance" {
            let id = request.id
            let name = request.attr("name") ?? ""
            if let old = entries[id], old.request.attr("identity") != request.attr("identity") ||
                old.request.attr("name") != request.attr("name") || request.has("invalidProperty") {
                entries.removeValue(forKey: id)?.binding?.close()
            }
            guard !request.has("invalidProperty") else { continue }
            let previous = entries[id]
            if previous?.request.attrs == request.attrs, previous?.active == active { continue }
            let entry = previous ?? Entry(app.makeService?(app, session, name), request, active)
            entries[id] = entry
            entry.request = request
            entry.active = active
            // Resolve first. Publishing during reconciliation would re-enter the resolver.
            let emit: @MainActor (String,String) -> Void = { [weak self, weak session, weak entry, weak app] event, value in
                Task { @MainActor in
                    guard let self, let app, let session, let entry, self.entries[id] === entry,
                        app.stack.last === session, self.epoch == app.client.generation,
                        self.token == app.client.tokens.token, self.profile == app.client.profile else { return }
                    if request.widget == "Effect" && (!entry.active || entry.request.attrs != request.attrs) { return }
                    session.send(id: id, event: event, value: value)
                }
            }
            if request.widget == "Effect" {
                if active { emit("run", request.attr("watch") ?? "") }
            } else {
                entry.binding?.refresh(request, active: active, emit: emit)
            }
        }
    }

    func dispatch(_ name: String, _ command: JSON) async -> JSON {
        let matches = entries.values.filter { ($0.request.attr("channel") ?? $0.request.attr("name")) == name }
        guard matches.count == 1, let entry = matches.first, let binding = entry.binding else { return .outcome("unavailable") }
        let result = await binding.dispatch(command)
        return entries[entry.request.id] === entry ? result : .outcome("cancelled")
    }

    func close() {
        let previous = entries
        entries.removeAll()
        previous.values.forEach { $0.binding?.close() }
    }
}
