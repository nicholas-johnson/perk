#if canImport(UIKit)
import CoreLocation
import EventKitUI
import PerkCore
import UIKit

/// Installed once per host. Presents only in response to an action.
@MainActor
final class DeviceActions: NSObject, @preconcurrency CLLocationManagerDelegate, @preconcurrency EKEventEditViewDelegate {
    private var manager: CLLocationManager?
    private var waiting: CheckedContinuation<JSON, Never>?
    private var timer: Task<Void, Never>?

    func run(_ name: String, _ args: [JSON]) async -> JSON {
        guard UIApplication.shared.applicationState == .active else { return .outcome("unavailable") }
        switch name {
        case "copy":
            guard let text = args.first?.string else { return .outcome("invalid") }
            UIPasteboard.general.string = text
            return .outcome("success")
        case "haptic":
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
            return .outcome("success")
        case "location":
            guard waiting == nil, Bundle.main.object(forInfoDictionaryKey: "NSLocationWhenInUseUsageDescription") != nil else { return .outcome("unavailable") }
            return await withCheckedContinuation { reply in
                waiting = reply
                let source = CLLocationManager()
                manager = source
                source.delegate = self
                timer = Task { [weak self] in
                    try? await Task.sleep(for: .seconds(30))
                    if !Task.isCancelled { self?.finish(.outcome("unavailable")) }
                }
                if source.authorizationStatus == .notDetermined { source.requestWhenInUseAuthorization() }
                else { locationManagerDidChangeAuthorization(source) }
            }
        default: break
        }
        var controller = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow?.rootViewController }.first
        while let next = controller?.presentedViewController { controller = next }
        guard let presenter = controller, !presenter.isBeingDismissed else { return .outcome("unavailable") }
        if name == "share", let text = args.first?.string {
            let sheet = UIActivityViewController(activityItems: [text], applicationActivities: nil)
            sheet.popoverPresentationController?.sourceView = presenter.view
            sheet.popoverPresentationController?.sourceRect = CGRect(x: presenter.view.bounds.midX, y: presenter.view.bounds.midY, width: 1, height: 1)
            return await withCheckedContinuation { reply in
                sheet.completionWithItemsHandler = { _, done, _, error in
                    reply.resume(returning: .outcome(error != nil ? "failed" : done ? "success" : "cancelled"))
                }
                presenter.present(sheet, animated: true)
            }
        }
        if name == "calendar", let info = args.first, let title = info["title"]?.string,
           let start = info["start"]?.number, let end = info["end"]?.number, start < end {
            let sheet = EKEventEditViewController()
            let store = EKEventStore()
            let event = EKEvent(eventStore: store)
            event.title = title
            event.startDate = Date(timeIntervalSince1970: start / 1000)
            event.endDate = Date(timeIntervalSince1970: end / 1000)
            sheet.eventStore = store
            sheet.event = event
            sheet.editViewDelegate = self
            sheet.isModalInPresentation = true
            presenter.present(sheet, animated: true)
            return .outcome("presented")
        }
        return .outcome("invalid")
    }

    func eventEditViewController(_ controller: EKEventEditViewController, didCompleteWith action: EKEventEditViewAction) {
        controller.dismiss(animated: true)
    }

    func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        guard self.manager === manager else { return }
        switch manager.authorizationStatus {
        case .authorizedWhenInUse, .authorizedAlways: manager.requestLocation()
        case .notDetermined: break
        default: finish(.outcome("denied"))
        }
    }
    func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
        if manager === self.manager { finish(.outcome("unavailable")) }
    }
    func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        guard manager === self.manager, let point = locations.last, point.horizontalAccuracy >= 0 else { return }
        finish(.outcome("success", data: .object([
            "latitude":.number(point.coordinate.latitude), "longitude":.number(point.coordinate.longitude),
            "accuracy":.number(point.horizontalAccuracy)
        ])))
    }
    private func finish(_ result: JSON) {
        timer?.cancel()
        manager?.delegate = nil
        manager = nil
        waiting?.resume(returning: result)
        waiting = nil
    }
}
#endif
