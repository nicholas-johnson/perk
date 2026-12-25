#if canImport(UIKit)
import AuthenticationServices
import PerkCore
import UIKit
import UserNotifications

@MainActor
final class PlatformUI: NSObject, ASWebAuthenticationPresentationContextProviding {
    static let shared = PlatformUI()
    weak var app: AppModel?
    private let actions = DeviceActions()
    private var browser: ASWebAuthenticationSession?
    private var pending: String?

    func install(_ app: AppModel) {
        self.app = app
        app.resetDeviceSessions = { [actions] in actions.reset() }
        if let path = pendingLocal {pendingLocal = nil;app.openReminder(path)}
        app.deviceAction = { [actions] name, args in await actions.run(name, args) }
        if let pending {
            self.pending = nil
            app.deliver(pending)
        }
        app.authenticate = { [weak self] launch, callback, completion in
            self?.signIn(launch, callback: callback, completion: completion)
        }
        if app.config.platform.push != nil {
            app.requestNotifications = { [weak self] in self?.notifications(prompt: true) }
            app.notificationIdentityChanged = { [weak self] signedIn in
                if signedIn { self?.notifications(prompt: false) }
                else { UIApplication.shared.unregisterForRemoteNotifications() }
            }
            notifications(prompt: false)
        }
    }

    private var pendingLocal:String?
    func localTap(_ path:String) {
        if let app {app.openReminder(path)} else {pendingLocal=path}
    }
    func tap(_ link: String) {
        if let app { app.deliver(link) }
        else { pending = link }
    }

    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first ?? ASPresentationAnchor()
    }

    private func signIn(_ url: URL, callback: URL, completion: @escaping (URL?) -> Void) {
        guard #available(iOS 17.4, *), let host = callback.host else {
            app?.alert = "Browser sign-in requires iOS 17.4 or later."
            completion(nil)
            return
        }
        let session = ASWebAuthenticationSession(url: url, callback: .https(host: host, path: callback.path)) { [weak self] url, _ in
            Task { @MainActor in
                self?.browser = nil
                completion(url)
            }
        }
        session.presentationContextProvider = self
        session.prefersEphemeralWebBrowserSession = true
        browser = session
        if !session.start() {
            browser = nil
            completion(nil)
        }
    }

    private func notifications(prompt: Bool) {
        Task {
            do {
                let center = UNUserNotificationCenter.current()
                if prompt {
                    guard try await center.requestAuthorization(options: [.alert, .badge, .sound]) else {
                        app?.pushEvent("denied")
                        return
                    }
                }
                let settings = await center.notificationSettings()
                switch settings.authorizationStatus {
                case .authorized, .provisional, .ephemeral: UIApplication.shared.registerForRemoteNotifications()
                default: break
                }
            } catch {
                app?.pushEvent("failed")
            }
        }
    }
}

/// The generated application installs this delegate only for opt-in APNs.
@MainActor
public final class PerkPushDelegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate {
    public func application(_ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        UNUserNotificationCenter.current().delegate = self
        return true
    }

    public func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken data: Data) {
        PlatformUI.shared.app?.pushEvent("token", token: data.map { String(format: "%02x", $0) }.joined())
    }

    public func application(_ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: Error) {
        PlatformUI.shared.app?.pushEvent("failed")
    }

    public nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse) async {
        if response.actionIdentifier == UNNotificationDefaultActionIdentifier,
           response.notification.request.trigger is UNTimeIntervalNotificationTrigger,
           let path=response.notification.request.content.userInfo["route"] as? String {
            await PlatformUI.shared.localTap(path)
            return
        }
        guard response.actionIdentifier == UNNotificationDefaultActionIdentifier,
              let link = response.notification.request.content.userInfo["url"] as? String else { return }
        await PlatformUI.shared.tap(link)
    }
}
#endif
