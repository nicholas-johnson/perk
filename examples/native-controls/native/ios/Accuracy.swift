import CoreLocation
import SwiftUI

struct Accuracy: View {
    let input: PerkAccuracy
    @StateObject private var request = Reading()
    @Environment(\.scenePhase) private var phase

    var body: some View {
        Button(input.prop_label) { request.start(input) }
            .disabled(request.busy)
            .onDisappear { request.stop() }
            .onChange(of: phase) { _, phase in
                if phase == .background { request.stop() }
            }
    }
}

@MainActor
private final class Reading: NSObject, ObservableObject, @preconcurrency CLLocationManagerDelegate {
    @Published private(set) var busy = false
    private var manager: CLLocationManager?
    private var input: PerkAccuracy?
    private var waitingForPermission = false

    func start(_ input: PerkAccuracy) {
        guard !busy else { return }
        let manager = CLLocationManager()
        self.manager = manager
        self.input = input
        busy = true
        manager.delegate = self
        manager.desiredAccuracy = kCLLocationAccuracyKilometer
        if manager.authorizationStatus == .notDetermined {
            waitingForPermission = true
            manager.requestWhenInUseAuthorization()
        } else {
            read(manager)
        }
    }

    func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        guard self.manager === manager, manager.authorizationStatus != .notDetermined else { return }
        if waitingForPermission {
            waitingForPermission = false
            read(manager)
        } else if manager.authorizationStatus == .denied || manager.authorizationStatus == .restricted {
            finish("Location permission denied")
        }
    }

    private func read(_ manager: CLLocationManager) {
        switch manager.authorizationStatus {
        case .authorizedAlways, .authorizedWhenInUse: manager.requestLocation()
        default: finish("Location permission denied")
        }
    }

    func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        guard self.manager === manager else { return }
        guard let accuracy = locations.last?.horizontalAccuracy, accuracy >= 0 else {
            return finish("Location unavailable")
        }
        input?.on_reading(accuracy.rounded(.up))
        finish("Ready")
    }

    func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
        guard self.manager === manager else { return }
        finish("Location unavailable")
    }

    private func finish(_ status: String) {
        let callback = input?.on_status
        stop()
        callback?(status)
    }

    func stop() {
        manager?.delegate = nil
        manager?.stopUpdatingLocation()
        manager = nil
        input = nil
        waitingForPermission = false
        busy = false
    }
}
