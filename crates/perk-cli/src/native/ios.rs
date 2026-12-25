//! The iOS half of `perk native`: writes an Xcode project, and drives
//! `xcodebuild` and `simctl`.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::{Check, Mode, Project, files, fill, output, remove, status, sync, tool, write};

/// `Assets.xcassets/Contents.json`, and the `info` every set in it carries.
const CATALOG: &str = r#"{"info":{"author":"xcode","version":1}}"#;

/// A string inside the quotes of a `project.pbxproj` value.
fn pbx(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out
}

/// The app's accent colour as an asset: the tint of its buttons and links.
/// With none set, the set is empty and the system's blue is used.
fn accent_colorset(accent: Option<&str>) -> String {
    let color = match accent.and_then(perk_compiler::config::parse_color) {
        Some([r, g, b]) => format!(r#","color":{{"color-space":"srgb","components":{{"red":"0x{r:02X}","green":"0x{g:02X}","blue":"0x{b:02X}","alpha":"1.000"}}}}"#),
        None => String::new(),
    };
    format!(r#"{{"colors":[{{"idiom":"universal"{color}}}],"info":{{"author":"xcode","version":1}}}}"#)
}

/// Writes the Xcode project and returns its directory.
pub(super) fn generate(project: &Project, server: &str) -> Result<PathBuf, String> {
    if project.name.contains("$(") || project.name.contains("${") {
        return Err(format!("`[native] name` in perk.toml is `{}`. Xcode reads `$(` as the start of a build setting, so an iOS app's name cannot hold it", project.name));
    }
    let extensions = super::extensions::Extensions::prepare(project, super::extensions::Target::Ios)?;
    let root = project.dir.join("ios");
    let team = project.config.native.apple_team.as_deref().unwrap_or("");
    let build = project.build.to_string();
    let native = &project.config.native;
    let entitlements = super::delivery::entitlements(project, &root.join("App/Perk.entitlements"))?;
    let values = [
        ("entitlements", entitlements),
        ("icon", if project.icon.is_some() { "AppIcon" } else { "" }),
        ("build", build.as_str()),
        ("team", team),
        ("name", &pbx(&project.name)),
        ("version", project.version.as_str()),
        ("id", project.id.as_str()),
    ];
    let web = super::web::Web::prepare(project, &root.join("App/web"))?;
    let template = super::web::optional(files::IOS_PROJECT, web.local(), "/* web");
    write(&root.join("App.xcodeproj/project.pbxproj"), fill(&template, &values).as_bytes())?;

    let app = root.join("App");
    let launch = super::web::optional(files::IOS_APP, native.push_action.is_some() || web.reminders, "UIApplicationDelegateAdaptor");
    write(&app.join("App.swift"), launch.as_bytes())?;
    // Only a debug app may talk to a server without TLS, and only to one
    // on this machine.
    let info = if project.mode == Mode::Run { files::IOS_INFO_DEBUG } else { files::IOS_INFO };
    let mut permissions = extensions.permissions.clone();
    if web.location && !permissions.contains("NSLocationWhenInUseUsageDescription") {
        permissions.push_str("<key>NSLocationWhenInUseUsageDescription</key><string>Get your current location when you request it.</string>\n");
    }
    if web.camera && !permissions.contains("<key>NSCameraUsageDescription</key>") {
        permissions.push_str("<key>NSCameraUsageDescription</key><string>Take a photo to upload when you choose the camera.</string>\n");
    }
    if web.biometric && !permissions.contains("NSFaceIDUsageDescription") {
        permissions.push_str("<key>NSFaceIDUsageDescription</key><string>Verify your identity when you request it.</string>");
    }
    if web.tracking || web.audio {
        let modes = format!("{}{}", if web.audio {"<string>audio</string>"} else {""}, if web.tracking {"<string>location</string>"} else {""});
        if let Some(index)=permissions.find("<key>UIBackgroundModes</key>").and_then(|i|permissions[i..].find("</array>").map(|j|i+j)){
            permissions.insert_str(index,&modes);
        }else{permissions.push_str(&format!("<key>UIBackgroundModes</key><array>{modes}</array>"))}
    }
    let info = info.replace("{{extensionPermissions}}", &permissions);
    write(&app.join("Info.plist"), info.as_bytes())?;
    write(&app.join("perk.json"), project.settings(server).as_bytes())?;
    write(&app.join("screens.json"), project.screens.as_bytes())?;

    let assets = app.join("Assets.xcassets");
    write(&assets.join("Contents.json"), CATALOG.as_bytes())?;
    write(&assets.join("AccentColor.colorset/Contents.json"), accent_colorset(project.accent.as_deref()).as_bytes())?;
    let icons = assets.join("AppIcon.appiconset");
    match &project.icon {
        Some(icon) => {
            write(&icons.join("icon.png"), icon)?;
            write(&icons.join("Contents.json"), br#"{"images":[{"filename":"icon.png","idiom":"universal","platform":"ios","size":"1024x1024"}],"info":{"author":"xcode","version":1}}"#)?;
        }
        None => {
            remove(&icons.join("icon.png"))?;
            remove(&icons.join("Contents.json"))?;
            let _ = std::fs::remove_dir(&icons);
        }
    }

    let perk = root.join("Perk");
    let mut package = files::IOS_PACKAGE.to_owned();
    let mut core = files::IOS_CORE.to_vec();
    let mut ui = files::IOS_UI.to_vec();
    extensions.install(&mut ui);
    let mut flags = Vec::new();
    if web.maps { flags.push(r#".define("PERK_MAP")"#); ui.extend_from_slice(files::IOS_MAP); }
    if web.downloads {
        flags.push(r#".define("PERK_DOWNLOAD")"#);
        ui.extend_from_slice(files::IOS_DOWNLOAD);
    }
    if web.store {
        flags.push(r#".define("PERK_STORE")"#);
        ui.extend_from_slice(files::IOS_STORE);
    }
    if web.playback { flags.push(r#".define("PERK_PLAYBACK")"#); }
    if web.photo { flags.push(r#".define("PERK_PHOTO")"#); }
    if web.camera { flags.push(r#".define("PERK_CAMERA")"#); }
    if web.enabled { flags.push(r#".define("PERK_WEB")"#); }
    if !flags.is_empty() {
        package = package.replace(r#"path: "Sources/PerkUI")"#,
            &format!(r#"path: "Sources/PerkUI", swiftSettings: [{}])"#, flags.join(", ")));
    }
    if web.enabled {
        package = package.replace(r#"path: "Sources/PerkCore")"#, r#"path: "Sources/PerkCore", swiftSettings: [.define("PERK_WEB")])"#);
        core.extend_from_slice(files::IOS_WEB_CORE);
        ui.extend_from_slice(files::IOS_WEB_UI);
    }
    write(&perk.join("Package.swift"), package.as_bytes())?;
    sync(&perk.join("Sources/PerkCore"), &core)?;
    sync(&perk.join("Sources/PerkUI"), &ui)?;
    Ok(root)
}

/// `Xcode 16.4` as `(16, 4)`.
fn xcode_version() -> Option<(u32, u32)> {
    let text = output(Command::new("xcodebuild").arg("-version"))?;
    let version = text.lines().next()?.strip_prefix("Xcode ")?;
    let mut parts = version.split('.').map(|p| p.trim().parse::<u32>().ok());
    Some((parts.next()??, parts.next().flatten().unwrap_or(0)))
}

fn need_xcode() -> Result<(u32, u32), String> {
    if !cfg!(target_os = "macos") {
        return Err("an iOS app is built with Xcode, which runs on a Mac only. Run this on a Mac, or in CI on a macOS runner".into());
    }
    match xcode_version() {
        Some(v) if v.0 >= 15 => Ok(v),
        Some((major, minor)) => Err(format!("Xcode {major}.{minor} is installed, and the app needs the iOS 17 SDK, which comes with Xcode 15 or newer. Update Xcode from the App Store")),
        None => Err("Xcode is not installed, or is not selected. Install it from the App Store, then run `sudo xcode-select -s /Applications/Xcode.app`".into()),
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Simulator {
    udid: String,
    name: String,
    booted: bool,
    /// The iOS it runs, as `[18, 6]`.
    os: Vec<u32>,
}

/// The iPhone simulators in `xcrun simctl list devices available --json`,
/// newest iOS first.
fn simulators(json: &str) -> Vec<Simulator> {
    let Ok(list) = serde_json::from_str::<serde_json::Value>(json) else { return Vec::new() };
    let mut found = Vec::new();
    for (runtime, devices) in list["devices"].as_object().into_iter().flatten() {
        // `com.apple.CoreSimulator.SimRuntime.iOS-18-6`
        let Some(version) = runtime.rsplit('.').next().and_then(|r| r.strip_prefix("iOS-")) else { continue };
        let os: Vec<u32> = version.split('-').filter_map(|p| p.parse().ok()).collect();
        for device in devices.as_array().into_iter().flatten() {
            let (Some(udid), Some(name)) = (device["udid"].as_str(), device["name"].as_str()) else { continue };
            // A simulator can have a custom name, even when selected by UDID.
            let iphone = device["deviceTypeIdentifier"].as_str().map_or_else(
                || name.starts_with("iPhone"),
                |kind| {
                    kind.rsplit('.')
                        .next()
                        .is_some_and(|model| model.starts_with("iPhone"))
                },
            );
            if device["isAvailable"].as_bool() == Some(false) || !iphone {
                continue;
            }
            found.push(Simulator { udid: udid.to_owned(), name: name.to_owned(), booted: device["state"] == "Booted", os: os.clone() });
        }
    }
    // Within one iOS, `simctl` lists the newest phones first.
    found.sort_by(|a, b| b.os.cmp(&a.os));
    found
}

/// The simulator to run in: the one asked for, else one that is already
/// open, else the first iPhone on the newest iOS.
fn pick(all: &[Simulator], wanted: Option<&str>) -> Result<Simulator, String> {
    let supported: Vec<&Simulator> = all.iter().filter(|s| s.os.first().is_some_and(|major| *major >= 17)).collect();
    if let Some(wanted) = wanted {
        let named: Vec<&Simulator> = supported.iter().copied().filter(|s| s.udid.eq_ignore_ascii_case(wanted) || s.name.eq_ignore_ascii_case(wanted)).collect();
        return match named.iter().find(|s| s.booted).or(named.first()) {
            Some(found) => Ok((*found).clone()),
            None => {
                let mut names: Vec<&str> = supported.iter().map(|s| s.name.as_str()).collect();
                names.dedup();
                Err(format!("there is no iPhone simulator named `{wanted}` on iOS 17 or newer. There is: {}", if names.is_empty() { "none".to_owned() } else { names.join(", ") }))
            }
        };
    }
    supported.iter().find(|s| s.booted).or(supported.first()).map(|s| (**s).clone()).ok_or_else(|| {
        "there is no iPhone simulator on iOS 17 or newer. Add one in Xcode > Settings > Components, or run `xcodebuild -downloadPlatform iOS`".to_owned()
    })
}

fn list_simulators() -> Vec<Simulator> {
    output(Command::new("xcrun").args(["simctl", "list", "devices", "available", "--json"])).map(|json| simulators(&json)).unwrap_or_default()
}

fn xcodebuild(root: &Path) -> Command {
    let mut command = Command::new("xcodebuild");
    command.current_dir(root).args(["-project", "App.xcodeproj", "-scheme", "App", "-derivedDataPath", "build", "-quiet"]);
    command
}

pub fn run(project: &Project, device: Option<&str>) -> Result<(), String> {
    let simulator = pick(&list_simulators(), device)?;
    // The simulator shares this machine's network.
    let server = format!("http://127.0.0.1:{}", project.dev_port()?);
    let root = generate(project, &server)?;

    // A simulator on an Apple silicon Mac can also run Intel builds, and
    // `xcodebuild` warns unless it is told which one to make.
    let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x86_64" };
    status(&format!("building the iOS app for {} (iOS {})", simulator.name, simulator.os.iter().map(u32::to_string).collect::<Vec<_>>().join(".")));
    tool(xcodebuild(&root).args(["-configuration", "Debug", "-destination", &format!("platform=iOS Simulator,id={},arch={arch}", simulator.udid), "build"]), "building the iOS app")?;
    let app = root.join("build/Build/Products/Debug-iphonesimulator/App.app");

    if !simulator.booted {
        status(&format!("starting {}", simulator.name));
        // Fails when another `perk` has just started it, which is fine.
        let _ = output(Command::new("xcrun").args(["simctl", "boot", &simulator.udid]));
    }
    let _ = output(Command::new("open").args(["-a", "Simulator", "--args", "-CurrentDeviceUDID", &simulator.udid]));
    tool(Command::new("xcrun").args(["simctl", "bootstatus", &simulator.udid, "-b"]).stdout(std::process::Stdio::null()), "starting the simulator")?;
    tool(Command::new("xcrun").args(["simctl", "install", &simulator.udid]).arg(&app), "installing the app in the simulator")?;
    let _ = output(Command::new("xcrun").args(["simctl", "terminate", &simulator.udid, &project.id]));
    tool(Command::new("xcrun").args(["simctl", "launch", &simulator.udid, &project.id]).stdout(std::process::Stdio::null()), "opening the app")?;
    status(&format!("`{}` is open in {}", project.name, simulator.name));
    Ok(())
}

/// What `xcodebuild -exportArchive` is told: a build for App Store
/// Connect, signed by Xcode with the team's distribution certificate.
fn export_options(team: &str, xcode: (u32, u32)) -> String {
    // Xcode 15.3 renamed the method.
    let method = if xcode >= (15, 3) { "app-store-connect" } else { "app-store" };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>method</key>
	<string>{method}</string>
	<key>destination</key>
	<string>export</string>
	<key>teamID</key>
	<string>{team}</string>
	<key>signingStyle</key>
	<string>automatic</string>
	<key>manageAppVersionAndBuildNumber</key>
	<false/>
	<key>uploadSymbols</key>
	<true/>
</dict>
</plist>
"#
    )
}

/// The Team ID a release is signed for.
fn team(project: &Project) -> Result<&str, String> {
    project.config.native.apple_team.as_deref().ok_or_else(|| {
        "`[native] apple_team` is not set in perk.toml. It is the ten-character Team ID of your Apple Developer account, shown under Membership details at https://developer.apple.com/account".to_owned()
    })
}

/// Says what is missing before anything is built.
pub fn check(project: &Project) -> Result<(), String> {
    need_xcode()?;
    if project.mode == Mode::Build {
        // The manifest decides whether an absent server is valid, after compilation.
        if project.config.native.server.is_some() { project.release_server()?; }
        team(project)?;
        if project.icon.is_none() {
            return Err("`[native] icon` is not set in perk.toml. The App Store needs an icon: an opaque PNG of 1024 by 1024".into());
        }
    }
    Ok(())
}

/// Builds the signed `.ipa` and returns where it is.
pub fn build(project: &Project) -> Result<PathBuf, String> {
    let xcode = need_xcode()?;
    let server = project.release_server()?;
    let team = team(project)?;
    let root = generate(project, &server)?;
    write(&root.join("ExportOptions.plist"), export_options(team, xcode).as_bytes())?;

    status(&format!("archiving `{}` {} ({}) for iOS", project.name, project.version, project.build));
    // Xcode signs with the account signed in to it, and makes the
    // certificate and the profile when the team has none yet.
    let signing = "the archive failed. If it is about signing: open Xcode > Settings > Accounts, sign in to the team in `[native] apple_team`, and run this again";
    tool(xcodebuild(&root).args(["-configuration", "Release", "-destination", "generic/platform=iOS", "-archivePath", "build/App.xcarchive", "-allowProvisioningUpdates", "archive"]), "archiving the iOS app").map_err(|e| format!("{e}\n{signing}"))?;
    status("signing it for the App Store");
    let mut export = Command::new("xcodebuild");
    export.current_dir(&root).args(["-exportArchive", "-archivePath", "build/App.xcarchive", "-exportPath", "build/export", "-exportOptionsPlist", "ExportOptions.plist", "-allowProvisioningUpdates", "-quiet"]);
    tool(&mut export, "exporting the .ipa")?;

    let made = root.join("build/export/App.ipa");
    let ipa = project.dir.join(format!("{}.ipa", project.package));
    std::fs::copy(&made, &ipa).map_err(|e| format!("copying {} to {}: {e}", made.display(), ipa.display()))?;
    Ok(ipa)
}

pub fn doctor() -> Vec<Check> {
    if !cfg!(target_os = "macos") {
        return vec![Check::missing("a Mac", "An iOS app is built with Xcode, which runs on macOS only.\nAndroid apps build on this machine; build the iOS app on a Mac or a macOS CI runner.")];
    }
    let mut checks = Vec::new();
    match xcode_version() {
        Some((major, minor)) if major >= 15 => checks.push(Check::ok(format!("Xcode {major}.{minor}"))),
        Some((major, minor)) => checks.push(Check::missing(format!("Xcode 15 or newer (found {major}.{minor})"), "Update Xcode from the App Store.")),
        None => {
            checks.push(Check::missing("Xcode", "Install Xcode from the App Store, open it once, then run:\n    sudo xcode-select -s /Applications/Xcode.app"));
            return checks;
        }
    }
    match pick(&list_simulators(), None) {
        Ok(simulator) => checks.push(Check::ok(format!("an iPhone simulator ({}, iOS {})", simulator.name, simulator.os.iter().map(u32::to_string).collect::<Vec<_>>().join(".")))),
        Err(_) => checks.push(Check::missing("an iPhone simulator on iOS 17 or newer", "Add one in Xcode > Settings > Components, or run:\n    xcodebuild -downloadPlatform iOS")),
    }
    checks
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"{"devices":{
        "com.apple.CoreSimulator.SimRuntime.iOS-16-4":[{"udid":"OLD","name":"iPhone 14","state":"Booted","isAvailable":true}],
        "com.apple.CoreSimulator.SimRuntime.iOS-17-5":[{"udid":"A","name":"iPhone 15","state":"Shutdown","isAvailable":true}],
        "com.apple.CoreSimulator.SimRuntime.iOS-18-6":[
            {"udid":"B","name":"iPhone 16 Pro","state":"Shutdown","isAvailable":true},
            {"udid":"C","name":"iPhone 16","state":"Shutdown","isAvailable":true},
            {"udid":"D","name":"iPad Air","state":"Booted","isAvailable":true},
            {"udid":"E","name":"iPhone 16e","state":"Shutdown","isAvailable":false}],
        "com.apple.CoreSimulator.SimRuntime.watchOS-11-5":[{"udid":"W","name":"Apple Watch","state":"Booted","isAvailable":true}]
    }}"#;

    #[test]
    fn the_newest_iphone_is_picked_unless_one_is_open() {
        let all = simulators(LIST);
        assert_eq!(all.iter().map(|s| s.udid.as_str()).collect::<Vec<_>>(), ["B", "C", "A", "OLD"]);
        assert_eq!(pick(&all, None).unwrap().udid, "B");
        assert_eq!(pick(&all, Some("iphone 16")).unwrap().udid, "C");
        assert_eq!(pick(&all, Some("a")).unwrap().udid, "A");
        let renamed = simulators(&LIST.replace(r#""name":"iPhone 15""#,
            r#""name":"Test lab","deviceTypeIdentifier":"com.apple.CoreSimulator.SimDeviceType.iPhone-15""#));
        assert_eq!(pick(&renamed, Some("A")).unwrap().name, "Test lab");
        // iOS 16 cannot run the app, even when its simulator is open.
        assert!(pick(&all, Some("iPhone 14")).unwrap_err().contains("iPhone 16 Pro, iPhone 16, iPhone 15"));

        let open = simulators(&LIST.replace(r#""udid":"A","name":"iPhone 15","state":"Shutdown""#, r#""udid":"A","name":"iPhone 15","state":"Booted""#));
        assert_eq!(pick(&open, None).unwrap().udid, "A");
        assert!(pick(&[], None).unwrap_err().contains("Xcode > Settings"));
    }

    #[test]
    fn the_project_is_written_from_the_settings() {
        let mut project = Project::sample("ios", Mode::Run);
        project.icon = Some(b"png".to_vec());
        generate(&project, "http://127.0.0.1:3011").unwrap();
        let files = project.written();
        let text = |name: &str| String::from_utf8(files.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("{name} was not written")).1.clone()).unwrap();
        for (name, bytes) in &files {
            assert!(!String::from_utf8_lossy(bytes).contains("{{"), "{name} has a placeholder left in it");
        }
        let pbx = text("ios/App.xcodeproj/project.pbxproj");
        assert!(pbx.contains(r#"INFOPLIST_KEY_CFBundleDisplayName = "Dan's \"Todos\" & <more>";"#), "{pbx}");
        assert!(pbx.contains(r#"PRODUCT_BUNDLE_IDENTIFIER = "com.example.todos";"#) && pbx.contains("CURRENT_PROJECT_VERSION = 42;") && pbx.contains(r#"MARKETING_VERSION = "2.1.0";"#));
        assert!(pbx.contains(r#"ASSETCATALOG_COMPILER_APPICON_NAME = "AppIcon";"#));
        assert!(text("ios/App/Info.plist").contains("NSAllowsLocalNetworking"));
        assert!(text("ios/App/perk.json").contains(r#""dev":true"#));
        assert_eq!(text("ios/App/screens.json"), project.screens);
        assert_eq!(text("ios/App/Assets.xcassets/AppIcon.appiconset/icon.png"), "png");
        assert_eq!(files.iter().filter(|(n, _)| n.starts_with("ios/Perk/Sources/")).count(), files::IOS_CORE.len() + files::IOS_UI.len());

        // The same folder, built for a store: no plain HTTP, and no icon now.
        project.mode = Mode::Build;
        project.icon = None;
        generate(&project, "https://todos.example.com").unwrap();
        let files = project.written();
        let text = |name: &str| String::from_utf8(files.iter().find(|(n, _)| n == name).unwrap().1.clone()).unwrap();
        assert!(!text("ios/App/Info.plist").contains("NSAllowsLocalNetworking"));
        assert!(text("ios/App/perk.json").contains(r#""dev":false"#));
        assert!(text("ios/App.xcodeproj/project.pbxproj").contains(r#"ASSETCATALOG_COMPILER_APPICON_NAME = "";"#));
        assert!(!files.iter().any(|(n, _)| n.contains("AppIcon")), "the old icon was left behind");
        std::fs::remove_dir_all(&project.dir).unwrap();

        let mut bad = Project::sample("ios-name", Mode::Run);
        bad.name = "$(HOME)".into();
        assert!(generate(&bad, "http://127.0.0.1:3011").unwrap_err().contains("build setting"));
    }

    #[test]
    fn a_name_is_escaped_for_the_project_file() {
        assert_eq!(pbx(r#"Dan's "Todos" \ more"#), r#"Dan's \"Todos\" \\ more"#);
    }

    #[test]
    fn the_accent_becomes_a_colour_asset() {
        assert_eq!(accent_colorset(None), r#"{"colors":[{"idiom":"universal"}],"info":{"author":"xcode","version":1}}"#);
        let set = accent_colorset(Some("#0a7"));
        let parsed: serde_json::Value = serde_json::from_str(&set).unwrap();
        assert_eq!(parsed["colors"][0]["color"]["components"], serde_json::json!({"red": "0x00", "green": "0xAA", "blue": "0x77", "alpha": "1.000"}));
    }

    #[test]
    fn the_export_is_for_the_app_store() {
        let options = export_options("ABCDE12345", (16, 4));
        assert!(options.contains("<string>app-store-connect</string>") && options.contains("<string>ABCDE12345</string>"), "{options}");
        assert!(export_options("ABCDE12345", (15, 2)).contains("<string>app-store</string>"));
    }
    #[test]
    fn camera_permission_follows_the_installed_screens() {
        let mut project = Project::sample("ios-camera", Mode::Run);
        for widget in ["Camera", "PhotoPicker", "Audio", "Video", "Text"] {
            let enabled = widget == "Camera";
            project.screens = serde_json::json!({"screens":[{"document":{"tree":[
                {"widget":"Screen","children":[{"widget":widget,"attrs":{}}]}
            ]}}]}).to_string();
            generate(&project, "http://127.0.0.1:3040").unwrap();
            let text = |name: &str| std::fs::read_to_string(project.dir.join(name)).unwrap();
            assert_eq!(text("ios/App/Info.plist").contains("NSCameraUsageDescription"), enabled);
            let settings = text("ios/Perk/Package.swift");
            assert_eq!(settings.contains("PERK_CAMERA"), enabled);
            assert_eq!(settings.contains("PERK_PHOTO"), matches!(widget, "Camera" | "PhotoPicker"));
            assert_eq!(settings.contains("PERK_PLAYBACK"), matches!(widget, "Video" | "Audio"));
        }
        std::fs::remove_dir_all(project.dir).unwrap();
    }

    #[test]
    fn web_runtime_follows_the_installed_screens() {
        let mut project = Project::sample("ios-web", Mode::Run);
        project.crate_dir = project.dir.join("source");
        write(&project.crate_dir.join("web/panel.html"), b"<p>Panel</p>").unwrap();
        project.screens = r#"{"screens":[{"document":{"tree":[{"widget":"WebView","attrs":{"policy":{"lit":"local"},"asset":{"lit":"panel.html"}}}]}}]}"#.into();
        for enabled in [true, false] {
            generate(&project, "http://127.0.0.1:3040").unwrap();
            let files = project.written();
            assert_eq!(files.iter().any(|(path, _)| path.ends_with("WebSurface.swift")), enabled);
            assert_eq!(project.dir.join("ios/App/web/panel.html").exists(), enabled);
            let settings = std::fs::read_to_string(project.dir.join("ios/Perk/Package.swift")).unwrap();
            assert_eq!(settings.contains("PERK_WEB"), enabled);
            project.screens = r#"{"screens":[]}"#.into();
        }
        std::fs::remove_dir_all(project.dir).unwrap();
    }

}

#[test]
fn associated_domains_and_push_are_opt_in() {
    let mut project = super::delivery::sample("ios-delivery");
    let root = generate(&project, "https://example.com").unwrap();
    let text = |name: &str| std::fs::read_to_string(root.join(name)).unwrap();
    let entitlements = text("App/Perk.entitlements");
    assert!(entitlements.contains("applinks:example.com") && entitlements.contains("applinks:auth.example.com"));
    assert!(entitlements.contains("development"));
    assert!(text("App/App.swift").contains("PerkPushDelegate"));
    assert_eq!(text("App.xcodeproj/project.pbxproj").matches("CODE_SIGN_ENTITLEMENTS").count(), 2);
    project.mode = Mode::Build;
    generate(&project, "https://example.com").unwrap();
    assert!(text("App/Perk.entitlements").contains("production"));
    project.config.native = Default::default();
    generate(&project, "https://example.com").unwrap();
    assert!(!root.join("App/Perk.entitlements").exists());
    assert!(!text("App/App.swift").contains("PerkPushDelegate"));
    assert!(!text("App.xcodeproj/project.pbxproj").contains("CODE_SIGN_ENTITLEMENTS"));
    std::fs::remove_dir_all(project.dir).unwrap();
}
