import Foundation
import Observation

/// The running app: the navigation stack, and what a link or an action does
/// to it. The views in PerkUI draw this and call back into it.
@MainActor
@Observable
public final class AppModel {
    public let config: AppConfig
    public private(set) var manifest: Manifest
    /// The screens on the navigation stack. The first is the root, and the
    /// last is the one in front.
    public private(set) var stack: [ScreenSession] = []
    /// A message for an alert, such as why an action failed.
    public var alert: String?
    /// Set when the server refuses this build. The app then shows only this.
    public private(set) var updateRequired: String?
    /// Opens a URL outside the app. The view layer sets this.
    @ObservationIgnored public var openURL: (URL) -> Void = { _ in }

    @ObservationIgnored public let client: Client

    @ObservationIgnored lazy var preferences = Preferences(client)
    public func flushPreferences() { preferences.flush() }

    public init(config: AppConfig, manifest: Manifest, tokens: TokenStore, transport: Transport = URLSessionTransport()) {
        self.config = config
        self.manifest = manifest
        client = Client(server: config.server, version: config.version, tokens: tokens, transport: transport)
        stack = [session(for: "/")]
        stack[0].start()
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
        #if PERK_WEB
        if let check = session.beforeLeaving {
            check { [weak self, weak session] in
                guard let self, let session, self.stack.last === session else { return }
                self.openNow(href, from: session)
            }
            return
        }
        #endif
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
        #if PERK_WEB
        if let current = stack.last, let check = current.beforeLeaving {
            check { [weak self, weak current] in
                guard let self, let current, self.stack.last === current else { return }
                self.popNow(to: count)
            }
            return
        }
        #endif
        popNow(to: count)
    }

    private func popNow(to count: Int) {
        preferences.flush()
        stack.removeSubrange(count...)
        // What the screen now in front shows may have changed while it was covered.
        stack[count - 1].reload(resetState: false)
    }

    /// The app came back to the foreground.
    public func resume() {
        stack.last?.reload(resetState: false)
    }

    /// Posts a `<Button action>` pressed on `session`, and follows the
    /// redirect the action answers with.
    @discardableResult
    public func post(action: String, fields: [Pair], from session: ScreenSession, upload: Upload? = nil) async -> Bool {
        guard !session.posting, stack.last === session else { return false }
        session.posting = true
        let result = await client.post(action: action, fields: fields.compactMap { pair in pair.text.map { Field(pair.name, $0) } }, upload: upload)
        preferences.identityChanged()
        session.posting = false
        switch result {
        case .success(let answer):
            #if PERK_WEB
            if let check = session.beforeLeaving {
                check { [weak self, weak session] in
                    guard let self, let session, self.stack.last === session else { return }
                    self.follow(answer.redirect, from: session)
                }
                return true
            }
            #endif
            follow(answer.redirect, from: session)
            return true
        case .failure(let failure):
            if !handle(failure, from: session) {
                alert = failure.text
            }
            return false
        }
    }

    /// Goes where an action's redirect says.
    ///
    /// A redirect to a screen already on the stack goes back to it. Any
    /// other screen takes the place of the one that posted, so signing in
    /// does not leave the login screen behind the account. Either way the
    /// screen starts again from its initial `$state` with fresh data, as a
    /// page does in a browser.
    private func follow(_ redirect: String?, from session: ScreenSession) {
        guard let at = index(of: session) else {
            stack.last?.reload(resetState: false)
            return
        }
        switch Routes.target(manifest.routes, current: session.path, href: redirect ?? "") {
        case .screen(let route, let path, let params, let query):
            if let existing = stack[...at].lastIndex(where: { sameText($0.path, path) && $0.query == query }), stack[existing].phase == .ready {
                stack.removeSubrange((existing + 1)...)
                stack[existing].reload(resetState: true)
            } else {
                let next = self.session(route: route, path: path, params: params, query: query)
                stack.removeSubrange(at...)
                stack.append(next)
                next.start()
            }
        case .web(let url):
            browse(client.url(url))
            session.reload(resetState: true)
        case .external(let url):
            browse(url)
            session.reload(resetState: true)
        case .none:
            session.reload(resetState: true)
        }
    }

    /// Deals with a failure that belongs to the whole app. Returns false for
    /// one the screen should show itself.
    func handle(_ failure: Failure, from session: ScreenSession) -> Bool {
        switch failure {
        case .updateRequired(let message):
            updateRequired = message
            return true
        case .unauthorized:
            preferences.identityChanged()
            // The login screen takes the place of the screen that needed a
            // user, so going back does not land on it again.
            guard let at = index(of: session), case .screen(let route, let path, let params, let query) = Routes.target(manifest.routes, current: session.path, href: config.loginPath), !sameText(path, session.path) else {
                return false
            }
            let login = self.session(route: route, path: path, params: params, query: query)
            stack.removeSubrange(at...)
            stack.append(login)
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
        stack = stack.map { old in
            var href = old.path
            if !old.query.isEmpty { href += "?" + Routes.formEncode(old.query) }
            return session(for: href)
        }
        for s in stack { s.start() }
    }
}
