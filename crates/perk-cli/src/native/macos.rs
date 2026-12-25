//! SwiftPM project and locally signed application bundle for the host Mac.
use super::{Check, Mode, Project, files, output, status, sync, tool, write};
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn doctor() -> Vec<Check> {
    if !cfg!(target_os = "macos") {
        return vec![Check::missing("macOS host", "Run on a Mac with macOS 14 or newer.")];
    }
    let mut checks = Vec::new();
    for (label, program, args) in [
        ("macOS", "sw_vers", &["-productVersion"][..]),
        ("macOS SDK", "xcrun", &["--sdk", "macosx", "--show-sdk-version"][..]),
    ] {
        let version = output(Command::new(program).args(args)).unwrap_or_default();
        if version
            .split('.')
            .next()
            .and_then(|v| v.parse::<u32>().ok())
            .is_some_and(|major| major >= 14)
        {
            checks.push(Check::ok(format!("{label} {}", version.trim())));
        } else {
            checks.push(Check::missing(
                format!("{label} 14 or newer"),
                "Use macOS 14 or newer with Xcode 15 or newer or matching Command Line Tools.",
            ));
        }
    }
    if let Some(version) = output(Command::new("xcrun").args(["swift", "build", "--version"])) {
        checks.push(Check::ok(version.trim()));
    } else {
        checks.push(Check::missing(
            "Swift Package Manager",
            "Install the Apple development tools with `xcode-select --install`.",
        ));
    }
    for name in ["codesign", "sips", "iconutil"] {
        if !Path::new("/usr/bin").join(name).is_file() {
            checks.push(Check::missing(name, "Install the macOS command line tools."));
        }
    }
    checks
}

pub fn check(project: &Project) -> Result<(), String> {
    if project.mode == Mode::Build {
        // The manifest decides whether an absent server is valid, after compilation.
        if project.config.native.server.is_some() { project.release_server()?; }
    }
    for check in doctor() {
        if !check.ok {
            return Err(format!("missing {}. {}", check.line, check.fix.unwrap_or_default()));
        }
    }
    Ok(())
}

fn xml(value: &str) -> String {
    value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

// Always derive paths from the Cargo package, never from a display name.
fn bundle(root: &Path, project: &Project) -> PathBuf {
    let dir = match project.mode {
        Mode::Run => root.to_owned(),
        Mode::Build => root.join("release"),
    };
    dir.join(format!("{}.app", project.package))
}

/// Check every branch, including the fallback screen, before packaging.
/// The mobile generators install these integrations, but PerkDesktop does not.
fn check_screens(project: &Project) -> Result<(), String> {
    use serde_json::Value;
    use std::collections::BTreeSet;

    fn visit(node: &Value, missing: &mut BTreeSet<String>) {
        match node {
            Value::Object(map) => {
                if map.contains_key("attrs")
                    && let Some(name) = node["widget"].as_str()
                    && matches!(
                        name,
                        "Audio"
                            | "Video"
                            | "Map"
                            | "Camera"
                            | "PhotoPicker"
                            | "Download"
                            | "Purchase"
                            | "RestorePurchases"
                            | "WebView"
                            | "NativeView"
                    )
                {
                    missing.insert(format!("<{name}>"));
                }
                for child in map.values() {
                    visit(child, missing);
                }
            }
            Value::Array(nodes) => {
                for child in nodes {
                    visit(child, missing);
                }
            }
            _ => {}
        }
    }

    let manifest: Value =
        serde_json::from_str(&project.screens).map_err(|e| format!("reading screens.json: {e}"))?;
    let mut problems = Vec::new();
    let screens = manifest["screens"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|screen| (screen["path"].as_str().unwrap_or("?"), &screen["document"]));
    for (path, document) in screens.chain([("not found", &manifest["not_found"])]) {
        let mut missing = BTreeSet::new();
        visit(&document["tree"], &mut missing);
        if !missing.is_empty() {
            problems.push(format!(
                "{path}: {}",
                missing.into_iter().collect::<Vec<_>>().join(", ")
            ));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "macOS does not support these native controls:\n  {}",
            problems.join("\n  ")
        ))
    }
}

fn generate(project: &Project) -> Result<PathBuf, String> {
    check_screens(project)?;
    let native = &project.config.native;
    for (configured, feature) in [
        (!native.link_hosts.is_empty(), "verified links"),
        (native.auth_start.is_some(), "system authentication sessions"),
        (native.push_action.is_some(), "push registration"),
    ] {
        if configured {
            status(&format!("warning: macOS does not install {feature}"));
        }
    }
    let (server, network) = match project.mode {
        Mode::Run => (
            format!("http://127.0.0.1:{}", project.dev_port()?),
            "<key>NSAppTransportSecurity</key><dict><key>NSAllowsLocalNetworking</key><true/></dict>",
        ),
        Mode::Build => (project.release_server()?, ""),
    };
    let root = project.dir.join("macos");
    write(
        &root.join("Package.swift"),
        include_bytes!("../../native/macos/Package.swift"),
    )?;
    sync(&root.join("Sources/PerkCore"), files::IOS_CORE)?;
    sync(&root.join("Sources/PerkUI"), files::IOS_UI)?;
    let tint = match project.accent.as_deref().and_then(perk_compiler::config::parse_color) {
        Some([r, g, b]) => format!(".tint(Color(.sRGB, red: {r}/255.0, green: {g}/255.0, blue: {b}/255.0))"),
        None => String::new(),
    };
    let app = include_str!("../../native/macos/App.swift").replace("// App tint", &tint);
    sync(&root.join("Sources/PerkApp"), &[("App.swift", &app)])?;

    let contents = bundle(&root, project).join("Contents");
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleIconFile</key><string>AppIcon.icns</string>
    <key>CFBundleExecutable</key><string>PerkApp</string>
    <key>CFBundleIdentifier</key><string>{}</string>
    <key>CFBundleName</key><string>{}</string>
    <key>CFBundleShortVersionString</key><string>{}</string>
    <key>CFBundleVersion</key><string>{}</string>
    <key>LSMinimumSystemVersion</key><string>14.0</string>
    <key>NSPrincipalClass</key><string>NSApplication</string>
    {network}
</dict>
</plist>
"#,
        xml(&project.id),
        xml(&project.name),
        xml(&project.version),
        project.build
    );
    write(&contents.join("Info.plist"), plist.as_bytes())?;
    let resources = contents.join("Resources");
    write(&resources.join("perk.json"), project.settings(&server).as_bytes())?;
    write(&resources.join("screens.json"), project.screens.as_bytes())?;
    Ok(root)
}

/// Build every standard macOS representation from the source artwork.
fn icon(project: &Project, root: &Path, app: &Path) -> Result<(), String> {
    let (name, artwork) = match project.icon.as_deref() {
        Some(png) => ("AppIcon.png", png),
        None => ("Perk.svg", include_bytes!("../../native/macos/Perk.svg").as_slice()),
    };
    let source = root.join(name);
    write(&source, artwork)?;
    let set = root.join("AppIcon.iconset");
    std::fs::create_dir_all(&set).map_err(|e| format!("creating {}: {e}", set.display()))?;
    for size in [16, 32, 128, 256, 512] {
        for scale in [1, 2] {
            let pixels = (size * scale).to_string();
            let suffix = if scale == 1 { "" } else { "@2x" };
            let file = set.join(format!("icon_{size}x{size}{suffix}.png"));
            tool(
                Command::new("sips")
                    .args(["-s", "format", "png", "-z", &pixels, &pixels])
                    .arg(&source)
                    .arg("--out")
                    .arg(file)
                    .stdout(std::process::Stdio::null()),
                "rendering the macOS icon",
            )?;
        }
    }
    tool(
        Command::new("iconutil")
            .args(["-c", "icns", "-o"])
            .arg(app.join("Contents/Resources/AppIcon.icns"))
            .arg(set),
        "packaging the macOS icon",
    )
}

pub fn build(project: &Project) -> Result<PathBuf, String> {
    let root = generate(project)?;
    let configuration = match project.mode {
        Mode::Run => "debug",
        Mode::Build => "release",
    };
    status("building the macOS app");
    let mut build = Command::new("xcrun");
    build
        .current_dir(&root)
        .args(["swift", "build", "-c", configuration, "--product", "PerkApp"]);
    tool(&mut build, "building the macOS app")?;
    let bin = output(build.arg("--show-bin-path")).ok_or("cannot locate the Swift build directory")?;
    let app = bundle(&root, project);
    icon(project, &root, &app)?;
    let executables = app.join("Contents/MacOS");
    std::fs::create_dir_all(&executables).map_err(|e| format!("creating {}: {e}", executables.display()))?;
    // Replace the executable atomically so a previous instance can keep running.
    let temp = root.join("PerkApp.tmp");
    std::fs::copy(PathBuf::from(bin.trim()).join("PerkApp"), &temp)
        .and_then(|_| std::fs::rename(&temp, executables.join("PerkApp")))
        .map_err(|e| format!("installing the Mac executable: {e}"))?;
    tool(
        Command::new("codesign").args(["--force", "--sign", "-"]).arg(&app),
        "signing the local app",
    )?;
    tool(
        Command::new("codesign").args(["--verify", "--strict"]).arg(&app),
        "verifying the local app signature",
    )?;
    Ok(app)
}

pub fn run(project: &Project) -> Result<(), String> {
    let app = build(project)?;
    tool(Command::new("open").arg("-n").arg(&app), "opening the macOS app")?;
    status(&format!("opened {}", app.display()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::Mode;
    use std::fs;

    #[test]
    fn reports_mobile_controls_by_route_before_writing_a_bundle() {
        let mut project = Project::sample("macos-controls", Mode::Run);
        project.screens = serde_json::json!({
            "screens": [{"path": "/shop", "document": {"tree": [
                {"widget": "Stack", "attrs": {}, "children": [
                    {"then": [{"widget": "Purchase", "attrs": {}}]},
                    {"widget": "Camera", "attrs": {}},
                    {"widget": "Camera", "attrs": {}}
                ]}
            ]}}],
            "not_found": {"tree": [{"widget": "WebView", "attrs": {}}]}
        })
        .to_string();
        let error = generate(&project).unwrap_err();
        assert!(error.contains("/shop: <Camera>, <Purchase>"));
        assert!(error.contains("not found: <WebView>"));
        assert!(!project.dir.join("macos").exists());
    }

    #[test]
    fn release_is_separate_and_requires_https() {
        let mut project = Project::sample("macos-release", Mode::Run);
        let root = generate(&project).unwrap();
        let debug = bundle(&root, &project).join("Contents/Resources/perk.json");
        let original = fs::read(&debug).unwrap();
        project.mode = Mode::Build;
        for server in [None, Some("http://localhost:3011".into())] {
            project.config.native.server = server;
            assert!(generate(&project).is_err());
        }
        project.config.native.server = Some("https://todos.example.com/".into());
        generate(&project).unwrap();
        let contents = root.join("release/todos.app/Contents");
        let info = fs::read_to_string(contents.join("Info.plist")).unwrap();
        assert!(!info.contains("NSAllowsLocalNetworking"));
        assert!(info.contains("AppIcon.icns"));
        let settings: serde_json::Value =
            serde_json::from_slice(&fs::read(contents.join("Resources/perk.json")).unwrap()).unwrap();
        assert_eq!(settings["dev"], false);
        assert_eq!(settings["server"], "https://todos.example.com");
        assert_eq!(fs::read(debug).unwrap(), original);
        fs::remove_dir_all(project.dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_icons_accept_default_and_configured_artwork() {
        let mut project = Project::sample("macos-icon", Mode::Build);
        let root = generate(&project).unwrap();
        let app = bundle(&root, &project);
        let icns = app.join("Contents/Resources/AppIcon.icns");
        icon(&project, &root, &app).unwrap();
        assert!(fs::read(&icns).unwrap().starts_with(b"icns"));
        let set = root.join("AppIcon.iconset");
        assert_eq!(fs::read_dir(&set).unwrap().count(), 10);
        let png = fs::read(set.join("icon_512x512@2x.png")).unwrap();
        assert_eq!(super::super::png_info(&png).map(|(w, h, _)| (w, h)), Some((1024, 1024)));
        project.icon = Some(png);
        fs::remove_file(&icns).unwrap();
        icon(&project, &root, &app).unwrap();
        assert!(fs::read(icns).unwrap().starts_with(b"icns"));
        fs::remove_dir_all(project.dir).unwrap();
    }

    #[test]
    fn generates_a_local_swift_package_and_debug_bundle() {
        let mut project = Project::sample("macos", Mode::Run);
        let root = generate(&project).unwrap();
        assert!(root.join("Sources/PerkCore/Session.swift").is_file());
        assert!(root.join("Sources/PerkUI/Widgets.swift").is_file());
        assert!(root.join("Sources/PerkUI/Desktop.swift").is_file());
        let app = root.join("Sources/PerkApp/App.swift");
        assert!(
            fs::read_to_string(&app)
                .unwrap()
                .contains(".commands { PerkDesktopCommands() }")
        );
        assert!(
            fs::read_to_string(&app)
                .unwrap()
                .contains("red: 43/255.0, green: 108/255.0, blue: 176/255.0")
        );
        let contents = root.join("todos.app/Contents");
        let info = fs::read_to_string(contents.join("Info.plist")).unwrap();
        assert!(info.contains("Dan's \"Todos\" &amp; &lt;more&gt;"));
        assert!(info.contains("com.example.todos"));
        let resources = contents.join("Resources");
        let settings: serde_json::Value =
            serde_json::from_slice(&fs::read(resources.join("perk.json")).unwrap()).unwrap();
        assert_eq!(settings["server"], "http://127.0.0.1:3011");
        assert_eq!(settings["dev"], true);
        project.screens = r#"{"v":1,"screens":[{"path":"/"}]}"#.into();
        project.accent = None;
        generate(&project).unwrap();
        assert!(!fs::read_to_string(&app).unwrap().contains(".tint("));
        assert_eq!(
            fs::read_to_string(resources.join("screens.json")).unwrap(),
            project.screens
        );
        fs::remove_dir_all(project.dir).unwrap();
    }
}
