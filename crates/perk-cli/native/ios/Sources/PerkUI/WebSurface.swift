#if canImport(UIKit) && PERK_WEB
import PerkCore
import SwiftUI
import WebKit

struct GuardedBack: ViewModifier {
    let session: ScreenSession
    @Environment(AppModel.self) private var app

    func body(content: Content) -> some View {
        let guarded = session.beforeLeaving != nil
        content.navigationBarBackButtonHidden(guarded)
            .toolbar {
                if guarded && app.stack.first !== session {
                    ToolbarItem(placement: .topBarLeading) {
                        Button("Back", systemImage: "chevron.backward") { app.pop(to: app.stack.count - 1) }
                    }
                }
            }
    }
}

struct WebSurface: View {
    let w: ResolvedWidget

    var body: some View {
        Group {
            // Earlier iOS releases provide no public API to decline file pickers.
            if #available(iOS 18.4, *), let policy = WebPolicy(w) {
                DocumentView(widget: w, policy: policy)
                    .id(policy)
            } else {
                Text("This document requires a valid policy and iOS 18.4 or later.")
            }
        }.modifier(Styled(style: Style(w), growsByDefault: true))
    }
}

@available(iOS 18.4, *)
private struct DocumentView: View {
    let widget: ResolvedWidget
    let policy: WebPolicy
    @StateObject private var host = WebHost()
    @Environment(ScreenSession.self) private var session
    @Environment(AppModel.self) private var app
    @Environment(\.scenePhase) private var phase

    var body: some View {
        ZStack {
            if let view = host.view {
                Browser(view: view).id(ObjectIdentifier(view))
                    .labelIfSet(widget.attr("label"))
            }
            if let error = host.problem {
                ContentUnavailableView {
                    Label("Cannot display document", systemImage: "exclamationmark.triangle")
                } description: {
                    Text(error)
                } actions: {
                    Button("Retry") {
                        if policy.launch == nil { host.start(retry: true) }
                        else {
                            // The grant may already be spent. Ask the data
                            // source for a new document capability.
                            session.send(id: widget.id, event: "status", value: "retry")
                            session.reload(resetState: false)
                        }
                    }
                }
            } else if !host.ready {
                ProgressView().accessibilityLabel("Loading document")
            }
        }
        .onAppear {
            host.configure(widget, policy: policy) { [weak session] type, value in
                session?.send(id: widget.id, event: type, value: value)
            } open: { [weak app] url in app?.openURL(url) }
            if policy.confirms {
                session.beforeLeaving = { [weak host] proceed in host?.ask(proceed) }
            }
            host.active(phase == .active)
        }
        .onChange(of: widget.attrs) { host.update(widget) }
        .onChange(of: phase) { host.active(phase == .active) }
        .onDisappear {
            if policy.confirms { session.beforeLeaving = nil }
            host.dispose()
        }
        .alert("Save not confirmed", isPresented: $host.choice) {
            Button("Retry") { host.retryDismissal() }
            Button("Stay", role: .cancel) { host.cancel() }
            Button("Discard and leave", role: .destructive) { host.proceed() }
        }
    }
}

private struct Browser: UIViewRepresentable {
    let view: WKWebView
    func makeUIView(context: Context) -> WKWebView { view }
    func updateUIView(_ uiView: WKWebView, context: Context) {}
}

/// Serve only one immutable document. No file URLs, directory reads or
/// network subresources are needed for a self-contained shell.
@MainActor
private final class Shell: NSObject, WKURLSchemeHandler {
    let url: URL
    let data: Data

    init(url: URL, data: Data) {
        self.url = url
        self.data = data
    }

    func webView(_ webView: WKWebView, start task: WKURLSchemeTask) {
        let headers = [
            "Content-Type": "text/html; charset=utf-8",
            "Content-Security-Policy": "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'",
        ]
        guard task.request.url == url,
              let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: headers) else {
            task.didFailWithError(URLError(.unsupportedURL))
            return
        }
        task.didReceive(response)
        task.didReceive(data)
        task.didFinish()
    }

    func webView(_ webView: WKWebView, stop task: WKURLSchemeTask) {}
}

/// WKUserContentController retains its handler. Keep the owner weak.
@available(iOS 18.4, *)
private final class Receiver: NSObject, WKScriptMessageHandler {
    weak var host: WebHost?
    init(_ host: WebHost) { self.host = host }
    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        host?.receive(message)
    }
}

@available(iOS 18.4, *)
@MainActor
final class WebHost: NSObject, ObservableObject, WKNavigationDelegate, WKUIDelegate {
    @Published private(set) var view: WKWebView?
    @Published private(set) var ready = false
    @Published private(set) var problem: String?
    @Published var choice = false
    private var widget: ResolvedWidget!
    private var policy: WebPolicy!
    private var event: (String, String) -> Void = { _, _ in }
    private var open: (URL) -> Void = { _ in }
    private var instance = ""
    private var initial = true
    private var committed = false
    private var foreground = true
    private var sent: [String: JSON] = [:]
    private var timeout: Task<Void, Never>?
    private var exchange: Task<Void, Never>?
    private var expiry: Task<Void, Never>?
    private var backTimeout: Task<Void, Never>?
    private var pending: String?
    private var leave: (() -> Void)?

    func configure(_ widget: ResolvedWidget, policy: WebPolicy,
                   event: @escaping (String, String) -> Void,
                   open: @escaping (URL) -> Void, shell: Data? = nil) {
        self.widget = widget
        self.policy = policy
        self.event = event
        self.open = open
        start(shell: shell)
    }

    func start(retry: Bool = false, shell: Data? = nil) {
        dispose()
        if retry { event("status", "retry") }
        event("status", "loading")
        problem = nil
        initial = true
        committed = false
        instance = UUID().uuidString
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.defaultWebpagePreferences.allowsContentJavaScript = policy.scripts
        config.preferences.javaScriptCanOpenWindowsAutomatically = false
        if let asset = policy.asset {
            let file = Bundle.main.resourceURL?.appendingPathComponent("web/" + asset)
            guard let bytes = shell ?? file.flatMap({ try? Data(contentsOf: $0) }) else {
                fail("Missing bundled document.")
                return
            }
            config.setURLSchemeHandler(Shell(url: policy.url, data: bytes), forURLScheme: "perk-local")
        }
        if policy.bridged {
            let controller = config.userContentController
            controller.add(Receiver(self), name: "perk")
            let source = "Object.defineProperty(window,'perk',{value:window.webkit.messageHandlers.perk})"
            controller.addUserScript(WKUserScript(source: source, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        }
        let browser = WKWebView(frame: .zero, configuration: config)
        browser.navigationDelegate = self
        browser.uiDelegate = self
        browser.allowsLinkPreview = false
        browser.scrollView.contentInsetAdjustmentBehavior = .never
        view = browser
        guard let launch = policy.launch else {
            browser.load(URLRequest(url: policy.url))
            return
        }
        let store = config.websiteDataStore.httpCookieStore
        exchange = Task { [weak self, weak browser] in
            do {
                let cookie = try await launch.redeem()
                try Task.checkCancellation()
                await store.setCookie(cookie)
                let cookies = await store.allCookies()
                guard !Task.isCancelled, let self, let browser, browser === self.view else { return }
                guard cookies.count == 1, let stored = cookies.first,
                      stored.name == cookie.name, stored.value == cookie.value,
                      stored.domain == cookie.domain, stored.path == "/", stored.isSecure, stored.isHTTPOnly else {
                    self.fail("The document session could not be established.")
                    return
                }
                if let deadline = cookie.expiresDate {
                    guard deadline > Date() else {
                        self.fail("The document session expired.")
                        return
                    }
                    self.expiry = Task { [weak self, weak browser] in
                        while deadline > Date() {
                            do { try await Task.sleep(for: .seconds(min(3600, deadline.timeIntervalSinceNow))) }
                            catch { return }
                        }
                        guard !Task.isCancelled, let self, let browser, self.view === browser else { return }
                        self.fail("The document session expired.")
                    }
                }
                browser.load(URLRequest(url: self.policy.url))
            } catch {
                guard !Task.isCancelled, let self, let browser, browser === self.view else { return }
                self.fail("The document could not be authorised. Retry to request access.")
            }
        }
    }

    func dispose() {
        exchange?.cancel()
        exchange = nil
        expiry?.cancel()
        expiry = nil
        timeout?.cancel()
        cancel()
        ready = false
        sent = [:]
        instance = ""
        view?.configuration.userContentController.removeScriptMessageHandler(forName: "perk")
        view?.navigationDelegate = nil
        view?.uiDelegate = nil
        view?.stopLoading()
        view = nil
    }

    private func fail(_ message: String, status: String = "failed") {
        let waiting = leave
        dispose()
        problem = message
        event("status", status)
        if let waiting { leave = waiting; choice = true }
    }

    func active(_ active: Bool) {
        guard foreground != active else { return }
        foreground = active
        if !active { event("status", "suspended") }
        else if ready { event("status", "ready"); update(widget) }
    }

    func ask(_ proceed: @escaping () -> Void) {
        guard leave == nil else { return }
        leave = proceed
        retryDismissal()
    }

    func retryDismissal() {
        guard ready else { choice = true; return }
        event("status", "back")
        pending = UUID().uuidString
        post("back", request: pending)
        backTimeout = Task { [weak self] in
            try? await Task.sleep(for: .seconds(10))
            guard !Task.isCancelled, let self else { return }
            pending = nil
            choice = true
        }
    }

    func cancel() {
        backTimeout?.cancel()
        pending = nil
        leave = nil
        choice = false
    }

    func proceed() {
        let action = leave
        cancel()
        action?()
    }

    func update(_ widget: ResolvedWidget) {
        self.widget = widget
        guard ready, foreground else { return }
        for name in policy.send.keys.sorted() {
            let value = widget.attrs["value-" + name] ?? .null
            if sent[name] == value { continue }
            sent[name] = value
            post(name)
            if !ready { return }
        }
    }

    private func post(_ name: String, request: String? = nil) {
        guard let browser = view, let raw = policy.packet(name, instance: instance, widget: widget, request: request) else {
            fail("Invalid or oversized document message.")
            return
        }
        // The script is constant. Payloads only ever cross as data.
        browser.callAsyncJavaScript("window.dispatchEvent(new MessageEvent('message',{data:raw}))",
                                    arguments: ["raw": raw], in: nil, in: .page) { [weak self, weak browser] result in
            if case .failure = result, let self, let browser, browser === self.view {
                self.fail("Document messaging failed.")
            }
        }
    }

    func receive(_ message: WKScriptMessage) {
        let frame = message.frameInfo
        let origin = frame.securityOrigin
        guard let view, view === message.webView, committed, frame.isMainFrame,
              origin.protocol == policy.url.scheme, origin.host == policy.url.host,
              (origin.port == 0 ? 443 : origin.port) == (policy.url.port ?? 443),
              let raw = message.body as? String,
              let incoming = policy.event(raw, instance: instance, ready: ready) else { return }
        switch incoming {
        case .incompatible: fail("This document needs another bridge version.")
        case .ready: finish()
        case .message(let type, let value): event(type, value)
        case .dismiss(let id): if id == pending { proceed() }
        }
    }

    private func finish() {
        timeout?.cancel()
        ready = true
        if foreground { event("status", "ready") }
        update(widget)
    }

    func webView(_ browser: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
        guard browser === view, action.targetFrame?.isMainFrame == true, let url = action.request.url else { return .cancel }
        if initial && url == policy.url {
            initial = false
            return .allow
        }
        if committed, action.sourceFrame.isMainFrame, action.navigationType == .linkActivated,
           policy.allowsExternal(url) { open(url) }
        return .cancel
    }

    func webView(_ browser: WKWebView, decidePolicyFor response: WKNavigationResponse) async -> WKNavigationResponsePolicy {
        guard browser === view, response.isForMainFrame, response.response.url == policy.url,
              response.canShowMIMEType, policy.asset != nil || (200..<300).contains((response.response as? HTTPURLResponse)?.statusCode ?? 0)
        else {
            if browser === view && !committed { fail("Document request was denied.") }
            return .cancel
        }
        return .allow
    }

    func webView(_ browser: WKWebView, didReceiveServerRedirectForProvisionalNavigation navigation: WKNavigation!) {
        if browser === view { fail("Document redirect was denied.") }
    }

    func webView(_ browser: WKWebView, didFinish navigation: WKNavigation!) {
        guard browser === view, browser.url == policy.url, !committed else { return }
        committed = true
        if !policy.bridged { finish(); return }
        timeout = Task { [weak self] in
            try? await Task.sleep(for: .seconds(10))
            if !Task.isCancelled { self?.fail("The document did not confirm its bridge version.") }
        }
        post("ready")
    }

    func webView(_ browser: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        if browser === view { fail("Unable to display the document.") }
    }

    func webView(_ browser: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        if browser === view && !committed { fail("Unable to load the document.") }
    }

    func webViewWebContentProcessDidTerminate(_ browser: WKWebView) {
        if browser === view { fail("The document process stopped.", status: "lost") }
    }

    func webView(_ webView: WKWebView, runOpenPanelWith parameters: WKOpenPanelParameters,
                 initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor ([URL]?) -> Void) {
        completionHandler(nil)
    }

    func webView(_ webView: WKWebView, decideMediaCapturePermissionsFor origin: WKSecurityOrigin,
                 initiatedBy frame: WKFrameInfo, type: WKMediaCaptureType) async -> WKPermissionDecision { .deny }

    func webView(_ webView: WKWebView, requestDeviceOrientationAndMotionPermissionFor origin: WKSecurityOrigin,
                 initiatedByFrame frame: WKFrameInfo, decisionHandler: @escaping @MainActor (WKPermissionDecision) -> Void) {
        decisionHandler(.deny)
    }
}
#endif
