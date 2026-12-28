import Foundation
import Observation
#if os(iOS)
import UIKit
#endif

/// The running app: the navigation stack, and what a link or an action does
/// to it. The views in PerkUI draw this and call back into it.
@MainActor
@Observable
public final class AppModel {
    public let config: AppConfig
    public private(set) var manifest: Manifest
    /// The screens on the navigation stack. The first is the root, and the
    /// last is the one in front.
    public private(set) var selected = 0
    private var stacks: [Int: [ScreenSession]] = [:]
    public private(set) var stack: [ScreenSession] {
        get { stacks[selected] ?? [] }
        set {
            let before = stacks[selected] ?? []
            for screen in before where !newValue.contains(where: { $0 === screen }) { screen.cancelQueries() }
            if before.last !== newValue.last { before.last?.cancelQueries() }
            stacks[selected] = newValue
            newValue.last?.resumeQueries()
        }
    }
    private var intended: String?
    @ObservationIgnored public var authenticate: ((URL, URL, @escaping (URL?) -> Void) -> Void)?
    @ObservationIgnored public var requestNotifications: (() -> Void)?
    @ObservationIgnored public var notificationIdentityChanged: ((Bool) -> Void)?
    @ObservationIgnored private var signingIn: Authentication?

    /// A message for an alert, such as why an action failed.
    @ObservationIgnored public var resetDeviceSessions: () -> Void = {}
    private func resetServices() {
        profileServices.reset()
        for screen in stacks.values.joined() { screen.closeServices() }
        resetDeviceSessions()
        collections.values.forEach { $0.lock() }
        collections.removeAll()
    }
    public func openReminder(_ path:String) {
        guard path.hasPrefix("/"), !path.hasPrefix("//"),let current = stack.last,
              case .screen = Routes.target(manifest.routes,current:current.path,href:path) else {return}
        open(path,from:current)
    }
    @ObservationIgnored public var deviceAction: (String, [JSON]) async -> JSON = { _, _ in .outcome("unavailable") }
    public var serviceForeground = true {
        didSet { if oldValue != serviceForeground { stack.last?.updateServices() } }
    }
    public let applicationServices = ServiceStore()
    public let profileServices = ServiceStore()
    @ObservationIgnored public var makeService: ((AppModel, ScreenSession, String) -> (any ServiceBinding)?)?
    @ObservationIgnored public var sessionActions: [String: @MainActor (ScreenSession, JSON) async -> JSON] = [:]
    @ObservationIgnored public var nativeActions: [String: (JSON) async -> JSON] = [:]
    public var alert: String?
    public var confirmingLeave = false
    @ObservationIgnored private var pendingLeave: (() -> Void)?

    func askBeforeLeaving(_ proceed: @escaping () -> Void) {
        guard pendingLeave == nil else { return }
        pendingLeave = proceed
        confirmingLeave = true
    }

    public func answerLeave(_ allow: Bool) {
        let pending = pendingLeave
        pendingLeave = nil
        confirmingLeave = false
        if allow { pending?() }
    }
    /// Set when the server refuses this build. The app then shows only this.
    public private(set) var updateRequired: String?
    /// Opens a URL outside the app. The view layer sets this.
    @ObservationIgnored public var openURL: (URL) -> Void = { _ in }

    @ObservationIgnored public let client: Client

    @ObservationIgnored var collections: [String: LocalCollection] = [:]
    @ObservationIgnored var shared: [String: Val] = [:]
    @ObservationIgnored lazy var preferences = Preferences(client)
    public func flushPreferences() { preferences.flush() }

    @ObservationIgnored private let hostDefaults: UserDefaults
    private var hostKey: String { "perk.linkHost." + PreferenceKey.digest(client.server) }

    public init(config: AppConfig, manifest: Manifest, tokens: TokenStore, transport: Transport = URLSessionTransport(), hostDefaults: UserDefaults = .standard) {
        self.hostDefaults = hostDefaults
        self.config = config
        self.manifest = manifest
        client = Client(config: config, tokens: tokens, transport: transport)
        if config.platform.hosts.count > 1, let saved = hostDefaults.string(forKey: hostKey),
           config.platform.hosts.contains(saved) { client.linkHost = saved }
        stack = [session(for: config.platform.tabs.first?.path ?? "/")]
        stack[0].start()
    }

    public func screens(_ tab: Int) -> [ScreenSession] { stacks[tab] ?? [] }

    public func select(_ tab: Int) {
        guard config.platform.tabs.indices.contains(tab), tab != selected else { return }
        if let current = stack.last, let check = current.beforeLeaving {
            check { [weak self, weak current] in
                guard let self, let current, self.stack.last === current else { return }
                self.selectNow(tab)
            }
            return
        }
        selectNow(tab)
    }

    private func selectNow(_ tab: Int) {
        preferences.flush()
        stack.last?.cancelQueries()
        selected = tab
        stack.last?.resumeQueries()
        if stack.isEmpty {
            stack = [session(for: config.platform.tabs[tab].path)]
            stack[0].start()
        }
    }

    func lockDevice() {
        resetServices()
        client.changeProfile(nil)
        client.tokens.token = nil
        collections.values.forEach { $0.lock() }
        collections.removeAll()
        shared.removeAll()
        for old in stacks.values.joined() { old.closePrivateContent() }
        client.downloads.identityChanged()
        preferences.identityChanged()
        notificationIdentityChanged?(false)
        intended = nil
        signingIn = nil
        alert = nil
        selected = 0
        let root = session(for: config.platform.tabs.first?.path ?? "/")
        stacks = [0: [root]]
        root.start()
    }

    /// Replace every private screen even if the session token stays the same.
    public func selectProfile(_ id: String?, from source: ScreenSession) {
        guard stack.last === source, client.profile != id else { return }
        if let id {
            guard (1...128).contains(id.utf8.count), id.utf8.allSatisfy({
                (48...57).contains($0) || (65...90).contains($0) || (97...122).contains($0) || [45,46,95].contains($0)
            }) else { return }
        }
        resetServices()
        client.changeProfile(id)
        for old in stacks.values.joined() { old.closePrivateContent() }
        client.downloads.identityChanged()
        preferences.identityChanged()
        intended = nil
        signingIn = nil
        alert = nil
        selected = 0
        let root = session(for: config.platform.tabs.first?.path ?? "/")
        stacks = [0: [root]]
        root.start()
    }

    public func deliver(_ raw: String) {
        guard let path = config.platform.path(for: raw), let current = stack.last,
              let route = URLComponents(string: raw)?.path,
              route != config.platform.start, route != config.platform.finish else { return }
        switch Routes.target(manifest.routes, current: current.path, href: path) {
        case .screen:
            if config.platform.hosts.count > 1, let host = URLComponents(string: raw)?.host, host != client.linkHost {
                switchHost(host, destination: path, from: current)
            } else {
                open(path, from: current)
            }
        case .web: browse(raw)
        default: break
        }
    }

    private func switchHost(_ host: String, destination: String? = nil, remember: Bool = true, from current: ScreenSession) {
        guard config.platform.hosts.count > 1, config.platform.hosts.contains(host),
              stack.last === current else { return }
        let proceed = { [weak self, weak current] in
            guard let self, let current, self.stack.last === current else { return }
            self.preferences.flush()
            guard !self.preferences.hasPendingOnce, !self.stacks.values.joined().contains(where: { $0.posting }) else {
                self.alert = "A save is in progress. Try switching sites again shortly."
                return
            }
            for old in self.stacks.values.joined() { old.closePrivateContent() }
            self.signingIn = nil
            self.intended = nil
            self.resetServices()
            self.client.linkHost = host
            self.client.downloads.identityChanged()
            if remember { self.hostDefaults.set(host, forKey: self.hostKey) }
            self.preferences.identityChanged()
            self.selected = 0
            let root = self.config.platform.tabs.first?.path ?? "/"
            self.stacks = [0: [self.session(for: root)]]
            if let destination, destination != root {
                self.openNow(destination, from: self.stack[0])
            } else {
                self.stack[0].start()
            }
        }
        if let check = current.leaveGuard { check(proceed); return }
        proceed()
    }

    private func signIn(from current: ScreenSession) {
        let attempt = Authentication()
        guard signingIn == nil, let authenticate, let launch = attempt.launch(config),
              let callback = config.platform.callback.flatMap(URL.init(string:)),
              let action = config.platform.finish else { return }
        signingIn = attempt
        authenticate(launch, callback) { [weak self, weak current] url in
            guard let self, self.signingIn?.state == attempt.state else { return }
            self.signingIn = nil
            guard let current, self.stack.last === current, let url,
                  let fields = attempt.exchange(url.absoluteString, platform: self.config.platform) else { return }
            Task { await self.post(action: action, fields: fields, from: current) }
        }
    }

    public func pushEvent(_ event: String, token: String = "") {
        guard let action = config.platform.push else { return }
        Task {
            await client.notify(action: action, fields: [Field("event", event), Field("platform", "ios"), Field("token", token)])
        }
    }

    /// A new screen for a path in the app, or the not-found screen.
    private func session(for href: String, from current: String = "/") -> ScreenSession {
        if case .screen(let route, let path, let params, let query) = Routes.target(manifest.routes, current: current, href: href) {
            return session(route: route, path: path, params: params, query: query)
        }
        return ScreenSession(document: nil, path: href, params: [:], query: [], client: client, app: self)
    }

    private func session(route: Int, path: String, params: [Field], query: [Field]) -> ScreenSession {
        var named: [String: String] = [:]
        for p in params { named[p.name] = p.value }
        return ScreenSession(document: manifest.documents[route], path: path, params: named, query: query, client: client, app: self)
    }

    private func index(of session: ScreenSession) -> Int? {
        stack.firstIndex { $0 === session }
    }

    private func browse(_ url: String) {
        if let url = URL(string: url) { openURL(url) }
    }

    /// Follows an `href` pressed on `session`. A path with a screen is
    /// pushed. Anything else goes to the browser.
    public func open(_ href: String, from session: ScreenSession) {
        if href.hasPrefix("perk:visit/") {
            let raw = "https://" + href.dropFirst("perk:visit/".count)
            guard let path = config.platform.path(for: raw), let host = URLComponents(string: raw)?.host,
                  let route = URLComponents(string: raw)?.path,
              route != config.platform.start, route != config.platform.finish,
                  case .screen = Routes.target(manifest.routes, current: session.path, href: path) else { return }
            switchHost(host, destination: path, remember: false, from: session)
            return
        }
        if href.hasPrefix("perk:host/") {
            switchHost(String(href.dropFirst("perk:host/".count)), from: session)
            return
        }
        if href == config.platform.start { signIn(from: session); return }
        if href == "perk:notifications" {
            if config.platform.push != nil { requestNotifications?() }
            return
        }
        if let check = session.beforeLeaving {
            check { [weak self, weak session] in
                guard let self, let session, self.stack.last === session else { return }
                self.openNow(href, from: session)
            }
            return
        }
        openNow(href, from: session)
    }

    private func openNow(_ href: String, from session: ScreenSession) {
        preferences.flush()
        switch Routes.target(manifest.routes, current: session.path, href: href) {
        case .screen(let route, let path, let params, let query):
            guard let at = index(of: session) else { return }
            let next = self.session(route: route, path: path, params: params, query: query)
            stack.removeSubrange((at + 1)...)
            stack.append(next)
            next.start()
        case .web(let url):
            browse(client.url(url))
        case .external(let url):
            browse(url)
        case .none:
            break
        }
    }

    /// The user went back, and `count` screens are left.
    public func pop(to count: Int) {
        guard count >= 1, count < stack.count else { return }
        if let current = stack.last, let check = current.leaveGuard {
            check { [weak self, weak current] in
                guard let self, let current, self.stack.last === current else { return }
                self.popNow(to: count)
            }
            return
        }
        popNow(to: count)
    }

    private func popNow(to count: Int) {
        preferences.flush()
        stack.removeSubrange(count...)
        // What the screen now in front shows may have changed while it was covered.
        stack[count - 1].uncover()
    }

    public private(set) var pollingSuspended = false

    #if os(iOS)
    @ObservationIgnored private var background: UIBackgroundTaskIdentifier = .invalid
    #endif
    func transferChanged() {
        if pollingSuspended && !collections.values.contains(where: { $0.hasTransfer }) { endTransfer() }
    }
    private func endTransfer() {
        if pollingSuspended {collections.values.forEach {$0.stop()}}
        #if os(iOS)
        if background != .invalid {
            UIApplication.shared.endBackgroundTask(background)
            background = .invalid
        }
        #endif
    }

    public func suspendPolling() {
        pollingSuspended = true
        #if os(iOS)
        if background == .invalid && collections.values.contains(where: { $0.hasTransfer }) {
            background = UIApplication.shared.beginBackgroundTask(withName:"Perk uploads") { [weak self] in
                Task { @MainActor in self?.endTransfer() }
            }
        }
        #endif
        collections.values.filter { !$0.hasTransfer }.forEach { $0.stop() }
        stack.last?.suspend()
    }

    /// The app came back to the foreground.
    public func resume() {
        pollingSuspended = false
        endTransfer()
        stack.last?.uncover()
        for store in collections.values { stack.last?.connect(store) }
    }

    /// Posts a `<Button action>` pressed on `session`, and follows the
    /// redirect the action answers with.
    @discardableResult
    public func post(action: String, fields: [Pair], from session: ScreenSession, upload: Upload? = nil, reset: String? = nil) async -> Bool {
        guard !session.posting, stack.last === session else { return false }
        let previous = client.tokens.token
        let clear = session.resetAfterSave(reset)
        session.posting = true
        let result = await client.post(action: action, fields: fields.compactMap { pair in pair.text.map { Field(pair.name, $0) } }, upload: upload)
        preferences.identityChanged()
        session.posting = false
        if case .failure(.message) = result, previous != client.tokens.token { return false }
        let changed = previous != client.tokens.token
        if changed {resetServices()}
        if stack.last !== session {
            if case .failure(.unauthorized) = result {
                _ = handle(.unauthorized, from: session)
                return false
            }
            // The user navigated while this post was pending. Apply any
            // identity transition but never follow the stale redirect.
            if changed, let active = stack.last {
                intended = nil
                notificationIdentityChanged?(client.tokens.token != nil)
                let fresh = self.session(for: client.tokens.token == nil ? config.loginPath : active.path)
                resetHistory(keeping: fresh)
                fresh.start()
            }
            return false
        }
        switch result {
        case .success(let answer):
            if !changed || previous == nil { clear() }
            let redirect = answer.redirect ?? (changed && client.tokens.token != nil ? intended : nil)
            if changed {
                intended = nil
                notificationIdentityChanged?(client.tokens.token != nil)
                // A previously signed-in document must disappear immediately,
                // including its web data store, pending queries and drafts.
                if previous != nil {
                    let fallback = client.tokens.token == nil ? config.loginPath : session.path
                    let href = redirect ?? fallback
                    if case .screen = Routes.target(manifest.routes, current: session.path, href: href) {
                        let replacement = self.session(for: href, from: session.path)
                        resetHistory(keeping: replacement)
                        replacement.start()
                    } else {
                        let replacement = self.session(for: fallback)
                        resetHistory(keeping: replacement)
                        replacement.start()
                        openNow(href, from: replacement)
                    }
                    return true
                }
                resetHistory(keeping: session)
            }
            if case .screen(_, let path, _, let query) = Routes.target(manifest.routes, current: session.path, href: redirect ?? ""),
               sameText(path,session.path), query == session.query {
                session.reload(resetState:false)
                return true
            }
            guard case .screen = Routes.target(manifest.routes, current:session.path, href:redirect ?? "") else {
                follow(redirect,from:session)
                return true
            }
            if let check = session.leaveGuard {
                check { [weak self, weak session] in
                    guard let self, let session, self.stack.last === session else { return }
                    self.follow(redirect, from: session)
                }
                return true
            }
            follow(redirect, from: session)
            return true
        case .failure(let failure):
            if !handle(failure, from: session) {
                alert = failure.text
            }
            return false
        }
    }

    /// Drop covered private views, including inactive tabs. Keep a freshly
    /// loaded tab root underneath the replacement when navigating at depth.
    private func resetHistory(keeping current: ScreenSession) {
        for old in stacks.values.joined() where old !== current { old.cancelQueries() }
        let rootPath = config.platform.tabs.isEmpty ? "/" : config.platform.tabs[selected].path
        if stack.count > 1, current.path != rootPath {
            let root = session(for: rootPath)
            stacks = [selected: [root, current]]
            root.start()
        } else {
            stacks = [selected: [current]]
        }
    }

    /// Goes where an action's redirect says.
    ///
    /// A redirect to a screen already on the stack goes back to it. Any
    /// other screen takes the place of the one that posted, so signing in
    /// does not leave the login screen behind the account. A surviving editor keeps its state.
    private func follow(_ redirect: String?, from session: ScreenSession) {
        guard let at = index(of: session) else {
            stack.last?.reload(resetState: false)
            return
        }
        switch Routes.target(manifest.routes, current: session.path, href: redirect ?? "") {
        case .screen(let route, let path, let params, let query):
            if let existing = stack[...at].lastIndex(where: { sameText($0.path, path) && $0.query == query }), stack[existing].phase == .ready {
                stack.removeSubrange((existing + 1)...)
                stack[existing].reload(resetState: false)
            } else {
                let next = self.session(route: route, path: path, params: params, query: query)
                stack.removeSubrange(at...)
                stack.append(next)
                next.start()
            }
        case .web(let url):
            browse(client.url(url))
            session.reload(resetState: false)
        case .external(let url):
            browse(url)
            session.reload(resetState: false)
        case .none:
            session.reload(resetState: false)
        }
    }

    /// Deals with a failure that belongs to the whole app. Returns false for
    /// one the screen should show itself.
    public func handle(_ failure: Failure, from session: ScreenSession) -> Bool {
        switch failure {
        case .updateRequired(let message):
            updateRequired = message
            return true
        case .unauthorized:
            preferences.identityChanged()
            resetServices()
            notificationIdentityChanged?(false)
            // The login screen takes the place of the screen that needed a
            // user, so going back does not land on it again.
            guard stack.last === session, case .screen(let route, let path, let params, let query) = Routes.target(manifest.routes, current: session.path, href: config.loginPath), !sameText(path, session.path) else {
                intended = nil
                signingIn = nil
                for old in stacks.values.joined() { old.closePrivateContent() }
                let closed = ScreenSession(document: nil, path: config.loginPath, params: [:], query: [], client: client, app: self)
                closed.closePrivateContent()
                stacks = [selected: [closed]]
                return true
            }
            intended = session.path + (session.query.isEmpty ? "" : "?" + Routes.formEncode(session.query))
            let login = self.session(route: route, path: path, params: params, query: query)
            resetHistory(keeping: login)
            login.start()
            return true
        case .notFound, .message:
            return false
        }
    }

    /// Replaces the app's screens with a newer build's, under `perk dev`.
    /// Every screen on the stack opens again at the same path.
    public func install(_ manifest: Manifest) {
        let unchanged = manifest.routes == self.manifest.routes && manifest.documents == self.manifest.documents && manifest.notFound == self.manifest.notFound
        self.manifest = manifest
        if unchanged {
            // Only the server changed. The screens keep their state.
            stack.last?.reload(resetState: false)
            return
        }
        for old in stacks.values.joined() { old.cancelQueries() }
        stacks = [selected: stack]
        stack = stack.map { old in
            var href = old.path
            if !old.query.isEmpty { href += "?" + Routes.formEncode(old.query) }
            return session(for: href)
        }
        for s in stack { s.start() }
    }
}
