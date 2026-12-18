//! Local SwiftPM project and debug application bundle for the host Mac.
use super::{Check, Project, files, output, status, sync, tool, write};
use std::path::PathBuf;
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
    checks
}

pub fn check() -> Result<(), String> {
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

fn generate(project: &Project) -> Result<PathBuf, String> {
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

    // Keep the display name out of filesystem paths.
    let contents = root.join(format!("{}.app/Contents", project.package));
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleExecutable</key><string>PerkApp</string>
    <key>CFBundleIdentifier</key><string>{}</string>
    <key>CFBundleName</key><string>{}</string>
    <key>CFBundleShortVersionString</key><string>{}</string>
    <key>CFBundleVersion</key><string>{}</string>
    <key>LSMinimumSystemVersion</key><string>14.0</string>
    <key>NSPrincipalClass</key><string>NSApplication</string>
    <key>NSAppTransportSecurity</key><dict><key>NSAllowsLocalNetworking</key><true/></dict>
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
    let server = format!("http://127.0.0.1:{}", project.dev_port()?);
    write(&resources.join("perk.json"), project.settings(&server).as_bytes())?;
    write(&resources.join("screens.json"), project.screens.as_bytes())?;
    Ok(root)
}

pub fn run(project: &Project) -> Result<(), String> {
    let root = generate(project)?;
    status("building the macOS app");
    let mut build = Command::new("xcrun");
    build
        .current_dir(&root)
        .args(["swift", "build", "--product", "PerkApp"]);
    tool(&mut build, "building the macOS app")?;
    let bin = output(build.arg("--show-bin-path")).ok_or("cannot locate the Swift build directory")?;
    let app = root.join(format!("{}.app", project.package));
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
    fn generates_a_local_swift_package_and_debug_bundle() {
        let mut project = Project::sample("macos", Mode::Run);
        let root = generate(&project).unwrap();
        assert!(root.join("Sources/PerkCore/Session.swift").is_file());
        assert!(root.join("Sources/PerkUI/Widgets.swift").is_file());
        let app = root.join("Sources/PerkApp/App.swift");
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
