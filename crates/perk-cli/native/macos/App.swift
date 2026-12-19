import PerkUI
import SwiftUI

@main
struct PerkDesktopApp: App {
    var body: some Scene {
        Window(Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as? String ?? "Perk", id: "main") {
            PerkLaunch()
                // App tint
                .frame(minWidth: 480, minHeight: 360)
        }
        .defaultSize(width: 960, height: 680)
        .commands { PerkDesktopCommands() }
    }
}
