import Foundation
import Observation

/// One screen on the navigation stack while the app runs: its `$state`, the
/// data its sources loaded, and the widget tree those two resolve to.
///
/// Arriving at a screen starts it from its initial `$state` and loads its
/// data again. Nothing is kept from an earlier visit.
@MainActor
@Observable
public final class ScreenSession: Identifiable {
    public enum Phase: Equatable, Sendable {
        /// The `load="server"` sources are on their way. Nothing is drawn yet.
        case signedOut
        case loading
        case ready
        /// The first load failed. The screen offers Retry.
        case failed(String)
        /// The server has nothing at this path, or the app has no such screen.
        case notFound
    }

    public nonisolated let id = UUID()
    /// The path this screen was opened with, such as `/blog/first`.
    public let path: String
    public let query: [Field]
    /// True when the document holds a `<List>`, a `<Scroll>`, or an
    /// `<Image zoom>`, which need a bounded screen. Otherwise the screen
    /// scrolls as a whole.
    public let scrollsItself: Bool
    /// True when the document holds a `<List>`.
    public let holdsList: Bool
    /// True when the document has a `<DataSource>`, so there is something
    /// to load again.
    public let loadsData: Bool

    public private(set) var phase: Phase = .loading
    public private(set) var resolved = Resolved()
    /// True while a `<Button action>` on this screen waits for its answer.
    public internal(set) var posting = false

    private let document: JSON?
    private let params: [String: String]
    private let hasServerSources: Bool
    private let hasInitialFields: Bool
    private var screen: Screen?
    private var entries: [DataEntry] = []
    /// Server sources that arrived and have not met their `<DataSource>` yet.
    private var arrived: [String: JSON] = [:]
    // Each reader owns its cache and timing. Initial reads of identical
    // arguments in this session may subscribe to the same transport task.
    private var readers: [String: (ticket: UUID, request: SourceRequest, share: Bool)] = [:]
    private var periods: [String: Int] = [:]
    private var inFlight: [String: Task<Void, Never>] = [:]
    /// Counts loads, so an answer to an earlier load is dropped.
    private var generation = 0
    private var loadTask: Task<Void, Never>?
    private var paused = false
    private var polling: [String: Task<Void, Never>] = [:]
    private var refreshing: Set<String> = []

    private var collections = [String:LocalCollection]()
    private var staged: [String: (file: Upload, token: String?, profile: String?)] = [:]
    @ObservationIgnored public var listPositions: [String:(key: String, offset: Double, height: Double)] = [:]
    private var sharedLoaded = false
    private var sharedNames: [String] { document?["storage"]?["shared"]?.array?.compactMap(\.string) ?? [] }

    public let screenServices = ServiceStore()
    @ObservationIgnored private let subscriptions = ServiceRegistry()
    @ObservationIgnored private var deliveries: [String: (UUID,Task<Void,Never>)] = [:]
    @ObservationIgnored private var serviceGeneration = 0
    public func updateServices() {
        guard let app, app.makeService != nil, !paused, app.stack.last === self else { return }
        subscriptions.update(resolved.services, session: self, app: app, active: !app.pollingSuspended && app.serviceForeground)
    }
    func closeServices() {
        serviceGeneration += 1
        subscriptions.close()
        screenServices.reset()
        for (_, task) in deliveries.values { task.cancel() }
        deliveries.removeAll()
    }
    func suspend() {
        updateServices()
        stopPolling()
        if document?["storage"] != nil { rebuild() }
    }

    func stopPolling() {
        collections.removeAll()
        sharedLoaded = false
        for task in polling.values { task.cancel() }
        polling.removeAll()
        periods.removeAll()
    }

    private func schedule(_ requests: [SourceRequest]) {
        if let app, app.pollingSuspended || app.stack.last !== self { return }
        let prior = periods
        // An unavailable result can make a poll expression return null.
        // Only a paused, loaded instance should refresh on resume.
        periods = Dictionary(requests.map { (key($0), $0.poll ?? (has($0) ? 0 : -1)) }, uniquingKeysWith: { first, _ in first })
        for k in polling.keys where periods[k] != prior[k] { polling.removeValue(forKey: k)?.cancel() }
        for request in requests {
            let k = key(request)
            guard let seconds = request.poll, seconds > 0, polling[k] == nil else { continue }
            polling[k] = Task { [weak self] in
                var resume = prior[k] == 0
                while !Task.isCancelled {
                    if !resume {
                        do { try await Task.sleep(for: .seconds(seconds)) } catch { return }
                    }
                    resume = false
                    guard let self, !Task.isCancelled, !self.paused else { return }
                    if self.inFlight[k] == nil { self.refresh(source: request.instance) }
                }
            }
        }
    }

    public func refresh(source: String) {
        let request = resolved.sources.first { $0.instance == source }
        arrived.removeValue(forKey: source)
        entries.removeAll { $0.source == source && ($0.args != request?.args || request?.hideStale == true) }
        guard let request else { rebuild(); return }
        let k = key(request)
        paged.remove(k)
        detach(k)
        if paused { entries.removeAll { $0.source == source } }
        else {
            refreshing.insert(k)
            fetch(request)
        }
        rebuild()
    }

    func closePrivateContent() {
        collections.values.forEach { $0.lock() }
        cancelQueries()
        screen = nil
        entries = []
        arrived = [:]
        resolved = Resolved()
        phase = .signedOut
    }

    func cancelQueries() {
        closeServices()
        paused = true
        stopPolling()
        refreshing.removeAll()
        generation += 1
        loadTask?.cancel()
        loadTask = nil
        cancelExcept([])
    }

    func resumeQueries() {
        guard paused else { return }
        paused = false
        if phase == .loading { start() }
        else if phase == .ready { rebuild() }
    }
    private let client: Client
    var preferenceBindings: [String: Binding] = [:]
    var preferenceDefaults: [String: String] = [:]
    weak var app: AppModel?
    public var beforeLeaving: ((@escaping () -> Void) -> Void)?
    var leaveGuard: ((@escaping () -> Void) -> Void)? {
        guard case .widget(let root) = resolved.tree.first, root.has("confirmLeave") else { return beforeLeaving }
        return { [weak self] proceed in
            self?.app?.askBeforeLeaving { [weak self] in
                guard let self, self.app?.stack.last === self else { return }
                if let web = self.beforeLeaving { web(proceed) } else { proceed() }
            }
        }
    }

    /// The most answers kept for one source. Going back to earlier
    /// arguments, as when a search is shortened, shows at once.
    private static let keptPerSource = 8

    init(document: JSON?, path: String, params: [String: String], query: [Field], client: Client, app: AppModel?) {
        self.document = document
        self.path = path
        self.params = params
        self.query = query
        self.client = client
        self.app = app
        var initialFields = false
        var server = false
        var sources = false
        var scrolls = false
        var list = false
        Self.scan(document?["tree"]) { node in
            if node["source"] != nil {
                sources = true
                if node["load"]?.string == "server" { server = true }
            }
            if let widget = node["widget"]?.string {
                #if PERK_WEB
                if widget == "WebView" { scrolls = true }
                #endif
                if widget == "TextField", node["attrs"]?["initial"] != nil { initialFields = true }
                if widget == "List" { list = true }
                if widget == "List" || (widget == "Scroll" && node["attrs"]?["horizontal"] == nil) { scrolls = true }
                if widget == "Image", node["attrs"]?["zoom"] != nil { scrolls = true }
            }
        }
        hasInitialFields = initialFields
        hasServerSources = server
        loadsData = sources
        scrollsItself = scrolls
        holdsList = list
        guard let document else {
            showNotFound()
            return
        }
        do {
            screen = try Screen(document: document, params: params)
        } catch {
            phase = .failed("\(error)")
        }
    }

    /// Every node of a document, top down.
    private static func scan(_ nodes: JSON?, _ visit: (JSON) -> Void) {
        for node in nodes?.array ?? [] {
            visit(node)
            scan(node["children"], visit)
            scan(node["body"], visit)
            scan(node["else"], visit)
            for arm in node["if"]?.array ?? [] {
                scan(arm["then"], visit)
            }
        }
    }

    public func message(_ key: String, _ fallback: String, locale: Locale = .current) -> String {
        guard let name = document?["storage"]?["messages"]?.string,
              let values = screen?.state[name] else { return fallback }
        for language in [locale.identifier.replacingOccurrences(of: "_", with: "-"), locale.language.languageCode?.identifier ?? "", "default"] {
            if case .str(let text) = values.get(language).get(key) { return text }
        }
        return fallback
    }

    /// The `<Screen title>`, for the navigation bar.
    public var title: String? {
        for node in resolved.tree {
            if case .widget(let w) = node, w.widget == "Screen" { return w.attr("title") }
        }
        return nil
    }

    /// Loads the screen for the first time. The app calls this once, when
    /// the screen is opened.
    public func start() {
        guard screen != nil, phase == .loading else { return }
        load(resetState: false, quiet: false)
    }

    /// Loads the first data again after it failed.
    public func retry() {
        guard screen != nil, case .failed = phase else { return }
        phase = .loading
        load(resetState: false, quiet: false)
    }

    /// Loads the data again and keeps what is on screen until it arrives.
    /// With `resetState`, every `$state` goes back to its initial value too,
    /// which is what a browser does when a form redirects to its own page.
    public func reload(resetState: Bool) {
        guard screen != nil else { return }
        switch phase {
        case .ready: load(resetState: resetState, quiet: true)
        case .failed: retry()
        case .loading, .notFound, .signedOut: break
        }
    }

    /// The same as `reload`, for pull-to-refresh: it returns when the data is in.
    public func refresh() async {
        guard screen != nil, phase == .ready else { return }
        await fetch(resetState: false, quiet: true)
    }

    private func load(resetState: Bool, quiet: Bool) {
        loadTask?.cancel()
        loadTask = Task {
            guard !Task.isCancelled else { return }
            await fetch(resetState: resetState, quiet: quiet)
        }
    }

    private func fetch(resetState: Bool, quiet: Bool) async {
        paged.removeAll()
        if quiet && !resetState && resolved.sources.contains(where: { $0.hideStale || $0.status != nil || $0.poll != nil }) {
            for request in resolved.sources { refresh(source: request.instance) }
            let pending = Array(inFlight.values)
            for request in pending { await request.value }
            return
        }
        stopPolling()
        refreshing.removeAll()
        cancelExcept([])
        generation += 1
        let mine = generation
        var values: [String: JSON] = [:]
        if hasServerSources {
            let result = await client.data(path: path, query: query)
            guard mine == generation, !Task.isCancelled else { return }
            switch result {
            case .success(let s):
                values = s
            case .failure(let failure):
                fail(failure, quiet: quiet)
                return
            }
        }
        if resetState, let document, let fresh = try? Screen(document: document, params: params) {
            editorGeneration += 1
            screen = fresh
        }
        entries = []

        arrived = values
        phase = .ready
        rebuild()
    }

    private func fail(_ failure: Failure, quiet: Bool) {
        if case .notFound = failure {
            showNotFound()
            return
        }
        if let app, app.handle(failure, from: self) { return }
        // A refresh that fails leaves the screen as it was.
        if !quiet { phase = .failed(failure.text) }
    }

    private func showNotFound() {
        cancelExcept([])
        phase = .notFound
        entries = []
        arrived = [:]
        screen = app?.manifest.notFound.flatMap { try? Screen(document: $0, params: [:]) }
        rebuild()
    }

    public private(set) var running = Set<String>()
    private var editorGeneration = 0
    private var busySlots=[String:String]()
    private var responses=[String:UUID]()

    func connect(_ local: LocalCollection, force: Bool = false) {
        local.connect(client, force: force, blocked: { [weak app] failure in
            if case .unauthorized = failure { app?.lockDevice() }
            else if let screen = app?.stack.last { _ = app?.handle(failure, from: screen) }
        }, changed: { [weak app] in app?.transferChanged(); app?.stack.last?.rebuild() })
    }

    public func attachment(_ name: String, id: String) async -> Data? {
        guard let store = collections[name] else { return nil }
        let data = await store.attachment(id)
        return collections[name] === store ? data : nil
    }

    public func capture(_ upload:Upload, for widget:ResolvedWidget) async -> Bool {
        guard let name=widget.attr("collection"), let store=collections[name],
              let id=await store.capture(upload.data), collections[name] === store else {return false}
        rebuild()
        send(id:widget.id,event:"file",value:id)
        return true
    }

    public func staged(_ handle: String) -> Data? {
        guard let item = staged[handle], item.token == client.tokens.token, item.profile == client.profile else { return nil }
        return item.file.data
    }

    public func stage(_ upload: Upload, replacing previous: String?) -> String? {
        guard !upload.data.isEmpty, upload.data.count <= 16_777_216 else { return nil }
        if let previous { staged[previous] = nil }
        let id = UUID().uuidString
        staged[id] = (upload, client.tokens.token, client.profile)
        rebuild()
        return id
    }

    private func perform(_ effect: String, _ args: [JSON]) async -> JSON? {
        guard let app else { return nil }
        let target = args.first?.string ?? ""
        switch effect {
        case "lock": app.lockDevice(); return nil
        case "put", "delete", "resolve", "sync", "read", "query", "cancelTransfer", "retryTransfer", "discardFile":
            guard let collection = collections[target] else { return .outcome("locked") }
            let reply = await collection.edit(effect, [.string(collection.name)] + args.dropFirst())
            if effect == "query" {return reply}
            rebuild()
            connect(collection, force: true)
            return reply
        case "command":
            guard args.count == 2, args[1].object != nil else { return .outcome("invalid") }
            switch await client.command(target, body: args[1]) {
            case .success(let reply): return reply["status"]?.string == nil ? .outcome("unknown") : reply
            case .failure(let failure): return app.handle(failure, from: self) ? nil : .outcome("unknown")
            }
        case "upload":
            guard args.count == 3, let handle = args[1].string, let item = staged[handle],
                  item.token == client.tokens.token, item.profile == client.profile,
                  let object = args[2].object else { return .outcome("invalid") }
            let fields = object.compactMap { key, value in value.string.map { Field(key, $0) } ?? value.number.map { Field(key, String($0)) } }
            switch await client.uploadCommand(target, file: item.file, fields: fields) {
            case .success(let reply): return reply["status"]?.string == nil ? .outcome("unknown") : reply
            case .failure(let failure): return app.handle(failure, from: self) ? nil : .outcome("unknown")
            }
        case "refresh":
            if target.isEmpty {
                await refresh()
            } else {
                refresh(source: target)
                if let request = resolved.sources.first(where: { $0.instance == target }),
                   let task = inFlight[key(request)] {
                    await task.value
                }
            }
            return .outcome("success")
        case "navigate": app.open(target, from: self); return .outcome("success")
        case "dispatch": return await subscriptions.dispatch(target, args.last ?? .null)
        case "native":
            if let fn = app.sessionActions[target] { return await fn(self, args.last ?? .null) }
            return await app.nativeActions[target]?(args.last ?? .null) ?? .outcome("unavailable")
        default: return await app.deviceAction(effect, args)
        }
    }

    private func invoke(_ program: ActionProgram, bound:Bound, id: String) {
        var snapshot = screen
        let epoch = client.generation
        let token = client.tokens.token
        let generation = editorGeneration
        let mounts = program.arguments.filter { $0.0.hasPrefix("@") }.map { ($0.1.text, screen?.mounts[$0.1.text]) }
        let serviceEpoch = serviceGeneration
        let lane = bound.actionKey ?? id
        let policy = bound.delivery
        let prior = deliveries[lane]?.1
        if policy == "latest" { prior?.cancel() }
        let ticket = UUID()
        let key = policy != "drop" ? ticket.uuidString : bound.actionKey.map { "key:" + $0 } ?? (program.key + mounts.compactMap { $0.1?.uuidString }.joined())
        guard !paused, running.insert(key).inserted else { return }
        let busy=bound.busy
        if let busy {
            busySlots[key]=busy
            screen?.set(busy,.bool(true))
            snapshot?.set(busy,.bool(true))
            rebuild(changed:[busy])
        }
        let task = Task { [weak self] in
            guard let self else { return }
            defer {
                if deliveries[lane]?.0 == ticket { deliveries.removeValue(forKey: lane) }
                running.remove(key)
                if let slot=busySlots.removeValue(forKey:key), generation==editorGeneration, !busySlots.values.contains(slot) {
                    screen?.set(slot,.bool(false))
                    rebuild(changed:[slot])
                }
            }
            if policy == "queue", let prior {
                await prior.value
                snapshot = nil
            }
            await program.run(read: {
                guard !Task.isCancelled, serviceEpoch == self.serviceGeneration, !self.paused, self.editorGeneration == generation, self.client.generation == epoch,
                      self.client.tokens.token == token,
                      mounts.allSatisfy({ self.screen?.mounts[$0.0] == $0.1 }) else { return nil }
                return snapshot ?? self.screen
            }, write: { name, value in
                snapshot?.set(name, value)
                self.screen?.set(name, value)
                self.rebuild(changed: [name])
            }, effect: {
                snapshot = nil
                return await self.perform($0, $1)
            })
        }
        if policy != "drop" {
            deliveries[lane] = (ticket, task)
        }
    }

    /// Runs the handler for `event` on the widget `id`, and draws the result.
    /// Capture the presenting scope before a conditional sheet disappears.
    public func dismissal(_ id: String) -> @MainActor () -> Void {
        var saved = Resolved()
        let key = id + " dismiss"
        saved.handlers[key] = resolved.handler(key)
        let epoch = client.generation, generation = editorGeneration, serviceEpoch = serviceGeneration
        let token = client.tokens.token
        var fired = false
        return { [weak self] in
            guard let self, !fired, !paused, app?.stack.last === self,
                  serviceEpoch == serviceGeneration, generation == editorGeneration, epoch == client.generation, token == client.tokens.token else { return }
            fired = true
            deliver(resolved.handler(key) == nil ? saved : resolved, id: id, event: "dismiss", value: nil)
        }
    }

    public func send(id: String, event: String, value: String? = nil) {
        deliver(resolved, id: id, event: event, value: value)
    }
    private func deliver(_ resolved: Resolved, id: String, event: String, value: String?) {
        guard var s = screen else { return }
        if let bound = resolved.handler(id + " " + event), bound.handler["run"] != nil {
            if let program = ActionProgram(bound, source: s, value: value) { invoke(program,bound:bound,id:id) }
            return
        }
        if s.dispatch(resolved, id: id, event: event, value: value) {
            screen = s
            let h = resolved.handler(id + " " + event)?.handler
            let keys = (h?["steps"]?.array ?? [h ?? .null]).compactMap { $0["set"]?.string }
            rebuild(changed: Set(keys))
        }
    }

    /// Reset only the submitted value, and only if the same editor still owns it.
    func resetAfterSave(_ slot: String?) -> () -> Void {
        guard let slot, let screen,
              let initial = document?["state"]?[String(slot.prefix { $0 != "@" })] else { return {} }
        let mount = screen.mounts[slot]
        let submitted = screen.state[slot]?.json
        return { [weak self] in
            guard let self, var current = self.screen, current.mounts[slot] == mount,
                  current.state[slot]?.json == submitted else { return }
            current.set(slot, Evaluate.eval(initial, Scope(state: [:], params: self.params)))
            self.screen = current
            self.rebuild()
        }
    }

    /// Custom controls can use the same client while their screen is active.
    public func command(_ path: String, body: JSON, key: String? = nil) async -> JSON? {
        guard phase == .ready, !paused, !posting else { return nil }
        let epoch = client.generation
        let invocation = key ?? path + (body.encoded ?? "")
        guard running.insert(invocation).inserted else { return nil }
        defer { running.remove(invocation) }
        let response = await client.command(path, body: body)
        guard !Task.isCancelled, screen != nil else { return nil }
        if case .failure(.unauthorized) = response {
            _ = app?.handle(.unauthorized, from: self)
            return nil
        }
        guard client.generation == epoch else { return nil }
        switch response {
        case .success(let result): return result
        case .failure(let failure):
            if app?.handle(failure, from: self) == true { return nil }
            return .object(["status": .string("unknown")])
        }
    }

    public func submit(_ widget: ResolvedWidget) async {
        guard !posting, !paused, let action = widget.attr("command"), let name = widget.attr("result"),
              let body = widget.attrs["body"] else { return }
        let slot = widget.attr("$owner") ?? name
        let mount = screen?.mounts[slot]
        let key = widget.attr("key").map {"key:" + $0} ?? action + (body.encoded ?? "")
        guard !running.contains(key) else {return}
        let ticket=UUID()
        responses[name]=ticket
        let generation=editorGeneration
        screen?.set(name, .obj(["status": .str("submitting")]))
        rebuild()
        guard let result = await command(action, body: body, key:key), mount == screen?.mounts[slot], generation==editorGeneration, responses[name]==ticket else { return }
        screen?.set(name, Val(json: result))
        if result["status"]?.string == "success", let source = widget.attr("invalidate") {
            refresh(source: source)
        } else { rebuild() }
    }

    /// Loads a source again after it failed.
    public func retry(source: String) {
        entries.removeAll { entry in
            if case .failed = entry.loaded { return sameText(entry.source, source) }
            return false
        }
        rebuild()
    }

    private func has(_ request: SourceRequest) -> Bool {
        entries.contains { sameText($0.source, request.instance) && $0.args == request.args }
    }

    private func key(_ request: SourceRequest) -> String {
        Routes.formEncode([Field("instance",request.instance)] + request.args.map { Field($0.name, $0.text.map { "+" + $0 } ?? "-") })
    }

    private func keep(_ entry: DataEntry) {
        entries.append(entry)
        let same = entries.indices.filter { sameText(entries[$0].source, entry.source) }
        if same.count > Self.keptPerSource {
            entries.remove(at: same[0])
        }
    }

    public private(set) var windowWidth = 0
    public var compact: Bool { Double(windowWidth) < (screen?.mediumWidth ?? 600) }

    // Preserve SwiftUI size classes for rows unless the app changes the cutoff.
    public func compactRow(sizeClassCompact: Bool) -> Bool {
        guard let screen, screen.mediumWidth != 600 else { return sizeClassCompact }
        return compact
    }

    public func resize(_ width: Int) {
        guard width > 0, width != windowWidth else { return }
        windowWidth = width
        rebuild()
    }

    /// Resolves the tree, and asks for any source the tree now needs.
    private func rebuild(changed: Set<String> = []) {
        guard var screen else {
            resolved = Resolved()
            return
        }
        if let storage = document?["storage"], !paused, app?.stack.last === self {
            for spec in storage["collections"]?.array ?? storage["collection"].map({[$0]}) ?? [] {
                guard let name = spec["name"]?.string, let status = spec["status"]?.string else {continue}
                let path = spec["path"]?.string ?? ""
                let scope = path.isEmpty ? PreferenceKey.account(client) : client.sessionIdentity ?? ""
                let id = JSON.array([scope,path,spec["id"]?.string ?? name].map(JSON.string)).encoded!
                if collections[name] == nil, let app, !app.pollingSuspended {
                    if app.collections[id] == nil { app.collections[id] = LocalCollection(spec,client) }
                    if let store = app.collections[id] { collections[name] = store; connect(store) }
                }
                if let store = collections[name] {
                    if changed.isEmpty || spec["query"]?.string != nil {store.apply(to:&screen,binding:spec)}
                } else {
                    screen.set(name, .list([]))
                    screen.set(status, .obj(["locked":.bool(true)]))
                }
            }
            for key in sharedNames {
                let id = PreferenceKey.account(client) + ":" + key
                if !sharedLoaded, let value = app?.shared[id] { screen.set(key,value) }
                else { app?.shared[id] = screen.state[key] }
            }
            sharedLoaded = true
        }
        let reuse = resolved
        var invalidated=changed
        if !changed.isEmpty, let spec=document?["storage"]?["collection"], spec["query"]?.string != nil, let key=spec["name"]?.string {invalidated.insert(key)}
        var next = screen.mounted(entries, width: windowWidth, previous: reuse, changed: invalidated)
        // A server source's answer belongs to the arguments its
        // `<DataSource>` has when it is first reached. One source can sit
        // inside another, so this repeats until nothing new is reached.
        while true {
            let reached = next.sources.filter { arrived[$0.name] != nil && !has($0) }
            if reached.isEmpty { break }
            for request in reached {
                if let value = arrived[request.name] {
                    keep(DataEntry(source: request.instance, args: request.args, loaded: .value(Val(json: value))))
                }
            }
            for request in reached { arrived.removeValue(forKey: request.name) }
            next = screen.mounted(entries, width: windowWidth)
        }
        var updated = hasInitialFields && screen.initialise(next)
        for request in next.sources {
            guard let name = request.status else { continue }
            let entry = entries.first { $0.source == request.instance && $0.args == request.args }
            let status: String
            if refreshing.contains(key(request)) { status = entry == nil ? "loading" : "stale" }
            else if case .value = entry?.loaded { status = "fresh" }
            else if case .failed = entry?.loaded { status = "failed" }
            else { status = "loading" }
            if screen.state[name]?.text != status {
                screen.set(name, .str(status))
                updated = true
            }
        }
        if updated {
            self.screen = screen
            next = screen.mounted(entries, width: windowWidth)
        }
        let changes = reconcile(next.tree, client: client)
        if !changes.isEmpty {
            var restored = screen
            for (id, value) in changes {
                guard let bound = next.handler(id + " input"), let base = bound.handler["set"]?.string else { continue }
                let slot = Scope(state: restored.state, params: params, bindings: bound.bindings).slot(base)
                switch restored.state[slot] {
                case .bool: if let b = Bool(value) { restored.set(slot, .bool(b)) }
                case .num: if let n = Double(value), n.isFinite { restored.set(slot, .num(n)) }
                default: _ = restored.dispatch(next, id: id, event: "input", value: value)
                }
            }
            next = restored.mounted(entries, width: windowWidth)
            screen = restored
        }
        self.screen = screen
        let live = Set(next.sources.map(\.instance))
        entries.removeAll { ($0.source.contains("@") || $0.source.contains("[")) && !live.contains($0.source) }
        resolved = next
        guard phase == .ready, !paused else { return }
        updateServices()
        cancelExcept(Set(next.sources.map(key)))
        schedule(next.sources)
        for request in next.sources where !has(request) && inFlight[key(request)] == nil {
            fetch(request, share: true)
        }
    }

    private func detach(_ k: String) {
        readers.removeValue(forKey: k)
        if let task = inFlight.removeValue(forKey: k), !inFlight.values.contains(task) { task.cancel() }
    }

    private func cancelExcept(_ live: Set<String>) {
        for k in inFlight.keys where !live.contains(k) {
            detach(k)
            refreshing.remove(k)
        }
    }

    private var paged: Set<String> = []

    func uncover() {
        updateServices()
        if resolved.sources.contains(where: { paged.contains(key($0)) }) {
            rebuild()
            for source in resolved.sources where !paged.contains(key(source)) { refresh(source: source.instance) }
        } else { reload(resetState: false) }
    }

    /// Request one continuation while keeping existing keyed rows on screen.
    public func more(_ name: String) {
        let requests = resolved.sources.filter { $0.instance == name }
        guard !paused, requests.count == 1, let request = requests.first, inFlight[key(request)] == nil,
              let entry = entries.first(where: { $0.source == name && $0.args == request.args }),
              case .value(let previous) = entry.loaded,
              case .str(let cursor) = previous.get("next"), !cursor.isEmpty else { return }
        paged.insert(key(request))
        let args = request.args + [Pair("cursor", cursor)]
        fetch(request, continuation: SourceRequest(name: request.name, load: request.load, args: args), previous: previous)
    }

    static func mergePage(_ previous: Val, _ page: Val) -> Val? {
        guard case .list(let rows) = previous.get("items"), case .list(let more) = page.get("items"),
              case .obj(var fields) = page, case .str(let cursor) = page.get("next") else { return nil }
        var ids = Set<Data>()
        var merged: [Val] = []
        for row in rows + more {
            guard case .str(let id) = row.get("id"), !id.isEmpty else { return nil }
            if ids.insert(Data(id.utf8)).inserted { merged.append(row) }
        }
        fields["items"] = .list(merged)
        if sameText(cursor, previous.get("next").text) { fields["next"] = .str("") }
        return .obj(fields)
    }

    private func fetch(_ request: SourceRequest, continuation: SourceRequest? = nil, previous: Val? = nil, share: Bool = false) {
        let k = key(request)
        let mine = generation
        if share, let peer = readers.first(where: {
            $0.value.share && $0.value.request.name == request.name && $0.value.request.args == request.args
        }) {
            readers[k] = (peer.value.ticket, request, true)
            inFlight[k] = inFlight[peer.key]
            return
        }
        let ticket = UUID()
        readers[k] = (ticket, request, share)
        inFlight[k] = Task {
            if share && request.debounce > 0 {
                do { try await Task.sleep(for: .milliseconds(request.debounce)) } catch { return }
            }
            let result = await client.data(path: path, query: query, source: continuation ?? request)
            guard !Task.isCancelled, mine == generation else { return }
            let recipients = readers.filter { $0.value.ticket == ticket }
            for (key, reader) in recipients {
                inFlight.removeValue(forKey: key)
                readers.removeValue(forKey: key)
                if refreshing.remove(key) != nil {
                    entries.removeAll { $0.source == reader.request.instance && $0.args == reader.request.args }
                }
            }
            @MainActor func deliver(_ loaded: Loaded) {
                for reader in recipients.values {
                    keep(DataEntry(source: reader.request.instance, args: reader.request.args, loaded: loaded))
                }
            }
            if let previous {
                if case .failure(let failure) = result, let app, app.handle(failure, from: self) { return }
                guard case .success(let values) = result, let value = values[request.name],
                      let merged = Self.mergePage(previous, Val(json: value)) else {
                    app?.alert = "Could not load more. Try again."
                    return
                }
                entries.removeAll { $0.source == request.instance && $0.args == request.args }
                keep(DataEntry(source: request.instance, args: request.args, loaded: .value(merged)))
                rebuild()
                return
            }
            switch result {
            case .success(let values):
                if let value = values[request.name] {
                    deliver(.value(Val(json: value)))
                } else {
                    deliver(.failed("The server sent no data for this part of the screen."))
                }
            case .failure(let failure):
                if case .notFound = failure {
                    showNotFound()
                    return
                }
                if let app, app.handle(failure, from: self) { return }
                deliver(.failed(failure.text))
            }
            rebuild()
        }
    }
}

extension Failure {
    /// The failure as a sentence to show.
    public var text: String {
        switch self {
        case .unauthorized: return "Please sign in."
        case .notFound: return "Not found."
        case .updateRequired(let message): return message
        case .message(let message): return message
        }
    }
}
