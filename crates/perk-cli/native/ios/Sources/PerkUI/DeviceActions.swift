#if canImport(UIKit)
  import CoreLocation
  import EventKitUI
  import LocalAuthentication
  import UserNotifications
  import AVFoundation
  import PerkCore
  import UIKit

  /// Installed once per host. Presents only in response to an action.
  @MainActor
  final class DeviceActions: NSObject, @preconcurrency CLLocationManagerDelegate, @preconcurrency
    EKEventEditViewDelegate
  {
    private var manager: CLLocationManager?
    private var waiting: CheckedContinuation<JSON, Never>?
    private var timer: Task<Void, Never>?

    private var tracking: CLLocationManager?
    private var latest = JSON.outcome("waiting")
    private var player: AVPlayer?
    private var biometric: LAContext?
    private var generation = 0

    func reset() {
      generation += 1
      biometric?.invalidate()
      biometric = nil
      tracking?.stopUpdatingLocation()
      tracking = nil
      latest = .outcome("waiting")
      stopAudio()
    }

    private func stopAudio() {
      if player != nil {
        player?.pause()
        player = nil
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
      }
    }

    func run(_ name: String, _ args: [JSON]) async -> JSON {
      guard UIApplication.shared.applicationState == .active else { return .outcome("unavailable") }
      let epoch = generation
      let input = args.first ?? .null
      switch name {
      case "directions":
        guard let lat = input["latitude"]?.number, let lon = input["longitude"]?.number,
          abs(lat) <= 90, abs(lon) <= 180,
          let url = URL(string: "https://maps.apple.com/?daddr=\(lat),\(lon)")
        else { return .outcome("invalid") }
        return .outcome(await UIApplication.shared.open(url) ? "presented" : "unavailable")
      case "biometric":
        let context = LAContext()
        guard biometric == nil,
          context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil)
        else { return .outcome("unavailable") }
        biometric = context
        defer { if biometric === context { biometric = nil } }
        do {
          let ok = try await context.evaluatePolicy(
            .deviceOwnerAuthenticationWithBiometrics, localizedReason: "Verify your identity")
          return .outcome(ok && epoch == generation ? "success" : "denied")
        } catch let error as LAError {
          return .outcome(
            [.userCancel, .appCancel, .systemCancel].contains(error.code) ? "cancelled" : "denied")
        } catch { return .outcome("unavailable") }
      case "cancelNotification":
        guard let id = input.string else { return .outcome("invalid") }
        let center = UNUserNotificationCenter.current()
        center.removePendingNotificationRequests(withIdentifiers: ["perk." + id])
        center.removeDeliveredNotifications(withIdentifiers: ["perk." + id])
        return .outcome("success")
      case "notify":
        guard let id = input["id"]?.string, !id.isEmpty, let title = input["title"]?.string,
          let seconds = input["seconds"]?.number, seconds >= 1
        else { return .outcome("invalid") }
        let center = UNUserNotificationCenter.current()
        do {
          guard try await center.requestAuthorization(options: [.alert, .sound]),
            epoch == generation
          else { return .outcome("denied") }
          let content = UNMutableNotificationContent()
          content.title = title
          content.body = input["body"]?.string ?? ""
          content.sound = .default
          content.userInfo = ["route": input["route"]?.string ?? "/"]
          let trigger = UNTimeIntervalNotificationTrigger(timeInterval: seconds, repeats: false)
          try await center.add(
            UNNotificationRequest(identifier: "perk." + id, content: content, trigger: trigger))
          return .outcome("success")
        } catch { return .outcome("failed") }
      case "playAudio":
        guard let src = input["src"]?.string, let url = URL(string: src), url.scheme == "https",
          url.host != nil
        else { return .outcome("invalid") }
        do {
          stopAudio()
          try AVAudioSession.sharedInstance().setCategory(.playback)
          try AVAudioSession.sharedInstance().setActive(true)
          player = AVPlayer(url: url)
          player?.play()
          return .outcome("started")
        } catch { return .outcome("unavailable") }
      case "audioControl":
        guard let player else { return .outcome("stopped") }
        switch input["action"]?.string {
        case "stop":
          stopAudio()
          return .outcome("stopped")
        case "pause": player.pause()
        case "resume": player.play()
        case "status": break
        default: return .outcome("invalid")
        }
        return .outcome(
          player.status == .failed ? "failed" : player.rate > 0 ? "playing" : "paused")
      case "startLocation":
        guard tracking == nil else { return .outcome("started") }
        let reading = await run("location", [])
        guard reading["status"]?.string == "success", generation == epoch else { return reading }
        let source = CLLocationManager()
        tracking = source
        latest = reading
        source.delegate = self
        source.distanceFilter = max(5, input["distance"]?.number ?? 25)
        source.showsBackgroundLocationIndicator = true
        source.allowsBackgroundLocationUpdates = true
        source.startUpdatingLocation()
        return reading
      case "stopLocation":
        tracking?.stopUpdatingLocation()
        tracking = nil
        latest = .outcome("waiting")
        return .outcome("stopped")
      case "locationStatus": return tracking == nil ? .outcome("stopped") : latest
      case "copy":
        guard let text = args.first?.string else { return .outcome("invalid") }
        UIPasteboard.general.string = text
        return .outcome("success")
      case "haptic":
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        return .outcome("success")
      case "location":
        guard waiting == nil,
          Bundle.main.object(forInfoDictionaryKey: "NSLocationWhenInUseUsageDescription") != nil
        else { return .outcome("unavailable") }
        return await withCheckedContinuation { reply in
          waiting = reply
          let source = CLLocationManager()
          manager = source
          source.delegate = self
          timer = Task { [weak self] in
            try? await Task.sleep(for: .seconds(30))
            if !Task.isCancelled { self?.finish(.outcome("unavailable")) }
          }
          if source.authorizationStatus == .notDetermined {
            source.requestWhenInUseAuthorization()
          } else {
            locationManagerDidChangeAuthorization(source)
          }
        }
      default: break
      }
      var controller = UIApplication.shared.connectedScenes.compactMap {
        ($0 as? UIWindowScene)?.keyWindow?.rootViewController
      }.first
      while let next = controller?.presentedViewController { controller = next }
      guard let presenter = controller, !presenter.isBeingDismissed else {
        return .outcome("unavailable")
      }
      if name == "share", let text = args.first?.string {
        let sheet = UIActivityViewController(activityItems: [text], applicationActivities: nil)
        sheet.popoverPresentationController?.sourceView = presenter.view
        sheet.popoverPresentationController?.sourceRect = CGRect(
          x: presenter.view.bounds.midX, y: presenter.view.bounds.midY, width: 1, height: 1)
        return await withCheckedContinuation { reply in
          sheet.completionWithItemsHandler = { _, done, _, error in
            reply.resume(
              returning: .outcome(error != nil ? "failed" : done ? "success" : "cancelled"))
          }
          presenter.present(sheet, animated: true)
        }
      }
      if name == "calendar", let info = args.first, let title = info["title"]?.string,
        let start = calendarMillis(info["start"]), let end = calendarEnd(info, start: start), start < end
      {
        let sheet = EKEventEditViewController()
        let store = EKEventStore()
        let event = EKEvent(eventStore: store)
        event.title = title
        event.startDate = Date(timeIntervalSince1970: start / 1000)
        event.endDate = Date(timeIntervalSince1970: end / 1000)
        if let link = info["url"]?.string, let url = URL(string: link) { event.url = url }
        if let notes = info["notes"]?.string { event.notes = notes }
        if let alarm = info["alarm"]?.number, alarm > 0 { event.addAlarm(EKAlarm(relativeOffset: -alarm * 60)) }
        sheet.eventStore = store
        sheet.event = event
        sheet.editViewDelegate = self
        sheet.isModalInPresentation = true
        presenter.present(sheet, animated: true)
        return .outcome("presented")
      }
      return .outcome("invalid")
    }

    func eventEditViewController(
      _ controller: EKEventEditViewController, didCompleteWith action: EKEventEditViewAction
    ) {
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
      if manager === tracking { latest = .outcome("unavailable") }
      if manager === self.manager { finish(.outcome("unavailable")) }
    }
    func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
      if manager === tracking, let point = locations.last, point.horizontalAccuracy >= 0 {
        latest = .outcome(
          "success",
          data: .object([
            "latitude": .number(point.coordinate.latitude),
            "longitude": .number(point.coordinate.longitude),
            "accuracy": .number(point.horizontalAccuracy),
          ]))
      }
      guard manager === self.manager, let point = locations.last, point.horizontalAccuracy >= 0
      else { return }
      finish(
        .outcome(
          "success",
          data: .object([
            "latitude": .number(point.coordinate.latitude),
            "longitude": .number(point.coordinate.longitude),
            "accuracy": .number(point.horizontalAccuracy),
          ])))
    }
    private func finish(_ result: JSON) {
      timer?.cancel()
      manager?.delegate = nil
      manager = nil
      waiting?.resume(returning: result)
      waiting = nil
    }

    private func calendarMillis(_ value: JSON?) -> Double? {
      if let n = value?.number, n.isFinite { return n }
      guard let text = value?.string, !text.isEmpty else { return nil }
      let formatter = ISO8601DateFormatter()
      let date = formatter.date(from: text) ?? {
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return formatter.date(from: text)
      }()
      return date.map { $0.timeIntervalSince1970 * 1000 }
    }

    private func calendarEnd(_ info: JSON, start: Double) -> Double? {
      if let end = calendarMillis(info["end"]) { return end }
      guard let minutes = info["minutes"]?.number, minutes > 0, minutes.isFinite else { return nil }
      return start + minutes * 60_000
    }
  }
#endif
