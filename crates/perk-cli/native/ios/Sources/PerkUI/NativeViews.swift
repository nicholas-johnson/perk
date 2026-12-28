#if canImport(UIKit) || os(macOS)
import PerkCore
import SwiftUI

private func nativeList<T>(_ raw: JSON?, decode: (JSON?) -> T?) -> [T]? {
    guard let values = raw?.array else { return nil }
    let decoded = values.compactMap { decode($0) }
    return decoded.count == values.count ? decoded : nil
}

@MainActor func installCustomActions(_ app: AppModel) {
    app.makeService = { app, session, name in
        switch name {
        // App services
        default: return nil
        }
    }
    // App actions
}

// App input types

/// One lifetime per mounted native view. An asynchronous callback kept by
/// an SDK must not update a later screen instance at the same node path.
struct NativeHost: View {
    let w: ResolvedWidget
    @Environment(ScreenSession.self) private var session
    @State private var lifetime = NativeMount()

    var body: some View {
        let mount = lifetime
        registeredView { event, value in
            mount.deliver { session.send(id: w.id, event: event, value: value) }
        }
        .onDisappear {
            mount.dispose()
            lifetime = NativeMount()
        }
    }

    @ViewBuilder
    private func registeredView(_ emit: @escaping @MainActor (String, String) -> Void) -> some View {
        if let invalid = w.attr("invalidProperty") {
            Text("Invalid property: " + invalid)
        } else {
        switch w.attr("name") {
        // App registrations
        default: Text("Native view unavailable")
        }
        }
    }
}
#endif
