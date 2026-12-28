#if canImport(UIKit) || os(macOS)
import PerkCore
import Security
import SwiftUI

/// The whole app. `perk native` generates an `App` whose window holds this
/// and nothing else.
///
/// It reads two files from the app bundle, both written by `perk native`:
/// `screens.json`, every screen the Perk compiler produced, and `perk.json`,
/// the settings from `[native]` in `perk.toml`.
public struct PerkLaunch: View {
    @State private var app: AppModel?
    @State private var problem: String?
    @State private var pendingURL: URL?

    public init() {}

    public var body: some View {
        Group {
            if let app {
                PerkRoot(app: app)
            } else if let problem {
                ContentUnavailableView {
                    Label("This app is not set up", systemImage: "wrench.and.screwdriver")
                } description: {
                    Text(problem)
                }
            } else {
                Color.clear
            }
        }
        .onOpenURL { url in
            if let app { app.deliver(url.absoluteString) }
            else { pendingURL = url }
        }
        .onContinueUserActivity(NSUserActivityTypeBrowsingWeb) { activity in
            guard let url = activity.webpageURL else { return }
            if let app { app.deliver(url.absoluteString) }
            else { pendingURL = url }
        }
        .onChange(of: app?.stack.first?.id) {
            if let app, let url = pendingURL {
                pendingURL = nil
                app.deliver(url.absoluteString)
            }
        }
        .task {
            guard app == nil, problem == nil else { return }
            do {
                app = try Self.load()
            } catch {
                problem = "\(error)"
            }
        }
    }

    @MainActor
    private static func load() throws -> AppModel {
        func read(_ name: String) throws -> JSON {
            guard let url = Bundle.main.url(forResource: name, withExtension: "json") else {
                throw ConfigError("\(name).json is missing from the app. Build it again with `perk native`.")
            }
            return try JSON.parse(try Data(contentsOf: url))
        }
        // Only a debug build talks to a dev server.
        #if DEBUG
        let debug = true
        #else
        let debug = false
        #endif
        let config = try AppConfig(json: try read("perk"), allowDev: debug)
        let manifest = try Manifest(json: try read("screens"))
        #if os(macOS) && DEBUG
        // Each ad hoc rebuild has a different signing identity. Do not prompt
        // for access to an earlier binary's Keychain session during launch.
        let tokens = MemoryTokenStore()
        #else
        let tokens = KeychainTokenStore(service: Bundle.main.bundleIdentifier ?? "perk")
        #endif
        let model = AppModel(config: config, manifest: manifest, tokens: tokens)
        installCustomActions(model)
        model.stack.last?.updateServices()
        return model
    }
}

/// The navigation stack, drawn from the app model.
struct PerkRoot: View {
    let app: AppModel
    @Environment(\.openURL) private var openURL
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        Group {
            if let message = app.updateRequired {
                ContentUnavailableView {
                    Label("Update required", systemImage: "arrow.down.circle")
                } description: {
                    Text(message)
                }
            } else {
                if app.config.platform.tabs.isEmpty {
                    navigation(0)
                } else {
                    TabView(selection: Binding(get: { app.selected }, set: app.select)) {
                        ForEach(app.config.platform.tabs.indices, id: \.self) { index in
                            navigation(index)
                                .tabItem { Text(app.config.platform.tabs[index].label) }
                                .tag(index)
                        }
                    }
                }
            }
        }
        .environment(app)
        .confirmationDialog("Leave without saving?", isPresented: Binding(
            get: { app.confirmingLeave }, set: { app.confirmingLeave = $0 }
        ), titleVisibility: .visible) {
            Button("Leave", role: .destructive) { app.answerLeave(true) }
            Button("Stay", role: .cancel) { app.answerLeave(false) }
        }
        .alert("Something went wrong", isPresented: alertShown) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(app.alert ?? "")
        }
        .onAppear {
            app.openURL = { url in openURL(url) }
            #if canImport(UIKit)
            PlatformUI.shared.install(app)
            #endif
        }
        .onChange(of: scenePhase, initial: true) { _, now in
            app.serviceForeground = now == .active
            // Back from the background: what the screen shows may be stale.
            if now == .background { app.suspendPolling(); app.flushPreferences() }
            if now == .active, app.pollingSuspended { app.resume() }
        }
        .task {
            if app.config.dev {
                await DevWatcher(app: app).run()
            }
        }
    }

    @ViewBuilder
    private func navigation(_ tab: Int) -> some View {
        if let root = app.screens(tab).first {
            let path = Binding<[UUID]>(
                get: { app.screens(tab).dropFirst().map(\.id) },
                set: { ids in if app.selected == tab { app.pop(to: ids.count + 1) } }
            )
            NavigationStack(path: path) {
                ScreenView(session: root)
                    .id(root.id)
                    .navigationDestination(for: UUID.self) { id in
                        if let session = app.screens(tab).first(where: { $0.id == id }) {
                            ScreenView(session: session)
                        }
                    }
            }
        } else {
            Color.clear
        }
    }

    private var alertShown: Binding<Bool> {
        Binding(
            get: { app.alert != nil },
            set: { shown in if !shown { app.alert = nil } }
        )
    }
}

/// The session token, in the Keychain. It is readable after the first
/// unlock and never leaves this device.
public final class KeychainTokenStore: TokenStore {
    private let service: String
    private let account = "session"
    private var cached: String?
    private var loaded = false

    public init(service: String) {
        self.service = service
    }

    private var query: [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
    }

    public var token: String? {
        get {
            if loaded { return cached }
            var q = query
            q[kSecReturnData as String] = true
            q[kSecMatchLimit as String] = kSecMatchLimitOne
            var found: CFTypeRef?
            if SecItemCopyMatching(q as CFDictionary, &found) == errSecSuccess, let data = found as? Data {
                cached = String(decoding: data, as: UTF8.self)
            }
            loaded = true
            return cached
        }
        set {
            cached = newValue
            loaded = true
            SecItemDelete(query as CFDictionary)
            guard let newValue, !newValue.isEmpty else { return }
            var q = query
            q[kSecValueData as String] = Data(newValue.utf8)
            q[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            SecItemAdd(q as CFDictionary, nil)
        }
    }
}
#endif
