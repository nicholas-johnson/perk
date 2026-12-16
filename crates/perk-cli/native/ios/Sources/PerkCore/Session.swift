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
    /// True when the document holds a `<List>` or a `<Scroll>`, which scroll
    /// themselves. Otherwise the screen scrolls as a whole.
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
    private var screen: Screen?
    private var entries: [DataEntry] = []
    /// Server sources that arrived and have not met their `<DataSource>` yet.
    private var arrived: [String: JSON] = [:]
    private var inFlight: Set<String> = []
    /// Counts loads, so an answer to an earlier load is dropped.
    private var generation = 0
    private let client: Client
    var preferenceBindings: [String: Binding] = [:]
    var preferenceDefaults: [String: String] = [:]
    weak var app: AppModel?
    #if PERK_WEB
    public var beforeLeaving: ((@escaping () -> Void) -> Void)?
    #endif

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
                if widget == "List" { list = true }
                if widget == "List" || widget == "Scroll" { scrolls = true }
            }
        }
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
        case .loading, .notFound: break
        }
    }

    /// The same as `reload`, for pull-to-refresh: it returns when the data is in.
    public func refresh() async {
        guard screen != nil, phase == .ready else { return }
        await fetch(resetState: false, quiet: true)
    }

    private func load(resetState: Bool, quiet: Bool) {
        Task { await fetch(resetState: resetState, quiet: quiet) }
    }

    private func fetch(resetState: Bool, quiet: Bool) async {
        generation += 1
        let mine = generation
        var values: [String: JSON] = [:]
        if hasServerSources {
            let result = await client.data(path: path, query: query)
            guard mine == generation else { return }
            switch result {
            case .success(let s):
                values = s
            case .failure(let failure):
                fail(failure, quiet: quiet)
                return
            }
        }
        if resetState, let document, let fresh = try? Screen(document: document, params: params) {
            screen = fresh
        }
        entries = []
        inFlight = []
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
        phase = .notFound
        entries = []
        arrived = [:]
        screen = app?.manifest.notFound.flatMap { try? Screen(document: $0, params: [:]) }
        rebuild()
    }

    /// Runs the handler for `event` on the widget `id`, and draws the result.
    public func send(id: String, event: String, value: String? = nil) {
        guard var s = screen else { return }
        if s.dispatch(resolved, id: id, event: event, value: value) {
            screen = s
            rebuild()
        }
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
        entries.contains { sameText($0.source, request.name) && $0.args == request.args }
    }

    private func key(_ request: SourceRequest) -> String {
        request.name + "?" + Routes.formEncode(request.args.map { Field($0.name, $0.text ?? "\u{0}") })
    }

    private func keep(_ entry: DataEntry) {
        entries.append(entry)
        let same = entries.indices.filter { sameText(entries[$0].source, entry.source) }
        if same.count > Self.keptPerSource {
            entries.remove(at: same[0])
        }
    }

    /// Resolves the tree, and asks for any source the tree now needs.
    private func rebuild() {
        guard let screen else {
            resolved = Resolved()
            return
        }
        var next = screen.resolve(entries)
        // A server source's answer belongs to the arguments its
        // `<DataSource>` has when it is first reached. One source can sit
        // inside another, so this repeats until nothing new is reached.
        while true {
            let reached = next.sources.filter { arrived[$0.name] != nil && !has($0) }
            if reached.isEmpty { break }
            for request in reached {
                if let value = arrived.removeValue(forKey: request.name) {
                    keep(DataEntry(source: request.name, args: request.args, loaded: .value(Val(json: value))))
                }
            }
            next = screen.resolve(entries)
        }
        let changes = reconcile(next.tree, client: client)
        if !changes.isEmpty {
            var restored = screen
            for (id, value) in changes {
                _ = restored.dispatch(next, id: id, event: "input", value: value)
            }
            self.screen = restored
            next = restored.resolve(entries)
        }
        resolved = next
        guard phase == .ready else { return }
        for request in next.sources where !has(request) && !inFlight.contains(key(request)) {
            fetch(request)
        }
    }

    private func fetch(_ request: SourceRequest) {
        let k = key(request)
        inFlight.insert(k)
        let mine = generation
        Task {
            let result = await client.data(path: path, query: query, source: request)
            guard mine == generation else { return }
            inFlight.remove(k)
            switch result {
            case .success(let values):
                if let value = values[request.name] {
                    keep(DataEntry(source: request.name, args: request.args, loaded: .value(Val(json: value))))
                } else {
                    keep(DataEntry(source: request.name, args: request.args, loaded: .failed("The server sent no data for this part of the screen.")))
                }
            case .failure(let failure):
                if case .notFound = failure {
                    showNotFound()
                    return
                }
                if let app, app.handle(failure, from: self) { return }
                keep(DataEntry(source: request.name, args: request.args, loaded: .failed(failure.text)))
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
