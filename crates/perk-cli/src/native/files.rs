//! The runtimes and project templates `perk native` writes, built into
//! this command the way `perk new`'s templates are. They live in
//! `crates/perk-cli/native`, where each runtime is also a project of its
//! own that runs the shared vectors.

/// `(file name, contents)` for files in one directory of `native/`.
macro_rules! embed {
    ($dir:literal: $($name:literal),* $(,)?) => {
        &[$(($name, include_str!(concat!("../../native/", $dir, "/", $name)))),*]
    };
}

/// The Swift core: no UI. Written to `Perk/Sources/PerkCore`.
pub const IOS_CORE: &[(&str, &str)] = embed!("ios/Sources/PerkCore":
    "Actions.swift",
    "Collection.swift",
    "AppModel.swift",
    "Client.swift",
    "DevWatcher.swift",
    "Downloads.swift",
    "Evaluate.swift",
    "JSON.swift",
    "Manifest.swift",
    "Platform.swift",
    "Preferences.swift",
    "Route.swift",
    "Screen.swift",
    "Session.swift",
    "Services.swift",
    "Value.swift",
);

/// The SwiftUI views. Written to `Perk/Sources/PerkUI`.
pub const IOS_UI: &[(&str, &str)] = embed!("ios/Sources/PerkUI":
    "CanvasWidget.swift",
    "ChartWidget.swift",
    "Controls.swift",
    "DeviceActions.swift",
    "Desktop.swift",
    "Flex.swift",
    "ImageZoom.swift",
    "Media.swift",
    "NativeViews.swift",
    "NativeServices.swift",
    "PerkApp.swift",
    "PlatformUI.swift",
    "ScreenView.swift",
    "Style.swift",
    "Widgets.swift",
);

pub const IOS_PACKAGE: &str = include_str!("../../native/ios/App/Package.swift");
pub const IOS_APP: &str = include_str!("../../native/ios/App/App.swift");
pub const IOS_PROJECT: &str = include_str!("../../native/ios/App/project.pbxproj");
pub const IOS_INFO: &str = include_str!("../../native/ios/App/Info.plist");
pub const IOS_INFO_DEBUG: &str = include_str!("../../native/ios/App/Info-Debug.plist");

/// The Kotlin core: no Android in it. Written to `dev/perk/core`.
pub const ANDROID_CORE: &[(&str, &str)] = embed!("android/core/src/main/kotlin/dev/perk/core":
    "Actions.kt",
    "Collection.kt",
    "AppModel.kt",
    "Client.kt",
    "DevWatcher.kt",
    "Downloads.kt",
    "Evaluate.kt",
    "Json.kt",
    "Manifest.kt",
    "Navigation.kt",
    "Preferences.kt",
    "Route.kt",
    "Screen.kt",
    "Session.kt",
    "Services.kt",
    "Val.kt",
);

/// The Compose views. Written to `dev/perk/ui`.
pub const ANDROID_UI: &[(&str, &str)] = embed!("android/ui/src/main/kotlin/dev/perk/ui":
    "CanvasWidget.kt",
    "ChartWidget.kt",
    "Controls.kt",
    "DeviceActions.kt",
    "Flex.kt",
    "ImageZoom.kt",
    "Media.kt",
    "NativeViews.kt",
    "NativeServices.kt",
    "NavigationUI.kt",
    "PerkApp.kt",
    "ScreenView.kt",
    "Style.kt",
    "Support.kt",
    "Theme.kt",
    "Widgets.kt",
);

pub const ANDROID_SETTINGS: &str = include_str!("../../native/android/app/settings.gradle.kts");
pub const ANDROID_ROOT_BUILD: &str = include_str!("../../native/android/app/build.gradle.kts");
pub const ANDROID_PROPERTIES: &str = include_str!("../../native/android/app/gradle.properties");
pub const ANDROID_APP_BUILD: &str = include_str!("../../native/android/app/app.gradle.kts");
pub const ANDROID_MANIFEST: &str = include_str!("../../native/android/app/AndroidManifest.xml");
pub const ANDROID_MANIFEST_DEBUG: &str = include_str!("../../native/android/app/AndroidManifest-debug.xml");
pub const ANDROID_NETWORK_DEBUG: &str = include_str!("../../native/android/app/network-debug.xml");
pub const ANDROID_NO_BACKUP: &str = include_str!("../../native/android/app/no-backup.xml");
pub const ANDROID_STRINGS: &str = include_str!("../../native/android/app/strings.xml");
pub const ANDROID_THEMES: &str = include_str!("../../native/android/app/themes.xml");
pub const ANDROID_THEMES_NIGHT: &str = include_str!("../../native/android/app/themes-night.xml");
pub const ANDROID_ICON: &str = include_str!("../../native/android/app/icon.xml");

/// The Gradle wrapper, so a build needs a JDK and the Android SDK and
/// nothing else. The wrapper checks the Gradle it downloads against the
/// checksum in its properties.
pub const GRADLEW: &str = include_str!("../../native/android/gradlew");
pub const GRADLEW_BAT: &str = include_str!("../../native/android/gradlew.bat");
pub const GRADLE_WRAPPER_JAR: &[u8] = include_bytes!("../../native/android/gradle/wrapper/gradle-wrapper.jar");
pub const GRADLE_WRAPPER_PROPERTIES: &str = include_str!("../../native/android/gradle/wrapper/gradle-wrapper.properties");

pub const IOS_MAP: &[(&str, &str)] = embed!("ios/Sources/PerkUI": "MapWidget.swift");
pub const ANDROID_MAP: &[(&str, &str)] = embed!("android/ui/src/main/kotlin/dev/perk/ui": "MapWidget.kt");
pub const IOS_DOWNLOAD: &[(&str, &str)] = embed!("ios/Sources/PerkUI": "DownloadWidget.swift");
pub const IOS_STORE: &[(&str, &str)] = embed!("ios/Sources/PerkUI": "Purchases.swift");
pub const ANDROID_DOWNLOAD: &[(&str, &str)] = embed!("android/ui/src/main/kotlin/dev/perk/ui": "DownloadWidget.kt");
pub const ANDROID_STORE: &[(&str, &str)] = embed!("android/ui/src/main/kotlin/dev/perk/ui": "Purchases.kt");

pub const IOS_WEB_CORE: &[(&str, &str)] = embed!("ios/Sources/PerkCore": "WebPolicy.swift");
pub const IOS_WEB_UI: &[(&str, &str)] = embed!("ios/Sources/PerkUI": "WebSurface.swift");
pub const ANDROID_WEB_CORE: &[(&str, &str)] = embed!("android/core/src/main/kotlin/dev/perk/core": "WebPolicy.kt");
pub const ANDROID_WEB_UI: &[(&str, &str)] = embed!("android/ui/src/main/kotlin/dev/perk/ui": "WebWidget.kt");

pub const ANDROID_PUSH: &[(&str, &str)] = embed!("android/ui/src/main/kotlin/dev/perk/ui": "Push.kt");

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;

    fn on_disk(dir: &str) -> BTreeSet<String> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("native").join(dir);
        std::fs::read_dir(&root).unwrap_or_else(|e| panic!("{}: {e}", root.display())).map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
    }

    fn embedded(list: &[(&str, &str)]) -> BTreeSet<String> {
        list.iter().map(|(name, _)| (*name).to_owned()).collect()
    }

    /// A source file added to a runtime has to be added to the list here,
    /// or the app `perk native` generates would not compile.
    #[test]
    fn every_runtime_source_is_embedded() {
        assert_eq!(embedded(&[IOS_CORE, IOS_WEB_CORE].concat()), on_disk("ios/Sources/PerkCore"));
        assert_eq!(embedded(&[IOS_UI, IOS_MAP, IOS_WEB_UI, IOS_DOWNLOAD, IOS_STORE].concat()), on_disk("ios/Sources/PerkUI"));
        assert_eq!(embedded(&[ANDROID_CORE, ANDROID_WEB_CORE].concat()), on_disk("android/core/src/main/kotlin/dev/perk/core"));
        assert_eq!(embedded(&[ANDROID_UI, ANDROID_MAP, ANDROID_WEB_UI, ANDROID_PUSH, ANDROID_DOWNLOAD, ANDROID_STORE].concat()), on_disk("android/ui/src/main/kotlin/dev/perk/ui"));
    }

    /// The wrapper downloads Gradle, so it must say which Gradle it expects.
    #[test]
    fn the_gradle_wrapper_checks_what_it_downloads() {
        assert!(GRADLE_WRAPPER_PROPERTIES.contains("distributionSha256Sum="), "{GRADLE_WRAPPER_PROPERTIES}");
        assert!(GRADLE_WRAPPER_PROPERTIES.contains("distributionUrl=https\\://services.gradle.org/distributions/"), "{GRADLE_WRAPPER_PROPERTIES}");
        assert!(GRADLE_WRAPPER_JAR.starts_with(b"PK"));
    }
}
