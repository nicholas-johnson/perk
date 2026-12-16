import PerkUI
import SwiftUI

// `perk native` wrote this project. The screens are in `screens.json`, and
// the settings from `[native]` in perk.toml are in `perk.json`. Change those
// in the Perk app, not here: this folder is written again on every build.

@main
struct PerkNativeApp: App {
    @UIApplicationDelegateAdaptor(PerkPushDelegate.self) var pushDelegate
    var body: some Scene {
        WindowGroup {
            PerkLaunch()
        }
    }
}
