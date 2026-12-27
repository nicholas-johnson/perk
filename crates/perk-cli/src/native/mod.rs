//! `perk native`: turns an app's `.native.perk` screens into an app
//! for iOS, Android or macOS.
//!
//! There is no Xcode or Gradle project to keep. Each run writes one under
//! `target/perk-native/<package>/`, from the templates and runtimes built
//! into this command, and then drives the platform's own tools:
//! `xcodebuild` and `simctl` for iOS, Gradle and `adb` for Android, SwiftPM for macOS.
//!
//! The app holds its screens (`screens.json`, which the Perk compiler
//! writes) and its settings (`perk.json`, from `[native]` in `perk.toml`).
//! Everything it shows is drawn by the runtime from those two files.

mod android;
mod delivery;
mod extensions;
mod files;
mod inspect;
mod ios;
mod macos;
mod replay;
mod web;

use std::io::{BufRead, BufReader};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use perk_compiler::FileConfig;

use crate::cargo::{self, Workspace};
use crate::{CliError, value};

pub const USAGE: &str = "\
usage: perk native <command> [options]

Builds the app's `.native.perk` screens into an app for iOS, Android or macOS.
SwiftUI and Jetpack Compose own navigation. Embedded web content is opt-in.

  perk native inspect <route> [--compare report.json|0.16 | --baseline-0.16] [--json] [-p package]
  perk native inspect --widgets [--json]
  perk native replay <route> <scenario.json> [--json] [-p package]
  perk native doctor               check which platforms this machine can build
  perk native run macos            open a debug app on this Mac and start `perk dev`
  perk native run ios|android      build a debug app, open it in a simulator
                                   or emulator, and start `perk dev` for it
  perk native build macos          build a locally signed release .app for this Mac
  perk native build ios|android    build the signed app a store accepts:
                                   an .ipa for iOS, an .aab for Android

Options for run and build:
  -p, --package   the application (default: the one in this directory)
  --offline       pass --offline to cargo

Options for run:
  --device <name> the simulator, emulator or connected phone to use
  --no-dev        do not start `perk dev` when the server is not running

The app's name, id, version, server and signing come from `[native]` in
perk.toml. `build android` reads the keystore's passwords from
$PERK_ANDROID_KEYSTORE_PASSWORD and $PERK_ANDROID_KEY_PASSWORD. They are
never written to a file.
";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Platform {
    Ios,
    Macos,
    Android,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// A debug app for a simulator, an emulator or a connected phone. It
    /// talks to `perk dev` on this machine.
    Run,
    /// A release app, signed locally on macOS or for a mobile store.
    Build,
}

struct Options {
    platform: Platform,
    package: Option<String>,
    device: Option<String>,
    start_dev: bool,
    cargo_flags: Vec<String>,
}

pub fn main(args: Vec<String>) -> Result<(), CliError> {
    let mut args = args.into_iter();
    match args.next().as_deref() {
        Some(cmd @ ("inspect" | "replay")) => inspect::main(cmd, args),
        Some("doctor") => doctor(args.collect()),
        Some("run") => go(Mode::Run, args.collect()),
        Some("build") => go(Mode::Build, args.collect()),
        Some("-h" | "--help" | "help") => Err(CliError::Help),
        Some(other) => Err(CliError::Usage(format!("unknown command `native {other}`"))),
        None => Err(CliError::Usage(String::new())),
    }
}

fn parse(mode: Mode, args: Vec<String>) -> Result<Options, CliError> {
    let mut platform = None;
    let mut opts = Options { platform: Platform::Ios, package: None, device: None, start_dev: true, cargo_flags: Vec::new() };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-p" | "--package" => opts.package = Some(value(&mut args, "--package")?),
            "--offline" => opts.cargo_flags.push(arg),
            "--device" if mode == Mode::Run => opts.device = Some(value(&mut args, "--device")?),
            "--no-dev" if mode == Mode::Run => opts.start_dev = false,
            "-h" | "--help" => return Err(CliError::Help),
            "macos" if platform.is_none() => platform = Some(Platform::Macos),
            "ios" if platform.is_none() => platform = Some(Platform::Ios),
            "android" if platform.is_none() => platform = Some(Platform::Android),
            other if other.starts_with('-') => return Err(CliError::Usage(format!("unknown option `{other}`"))),
            other => return Err(CliError::Usage(format!("unexpected argument `{other}`; expected one native platform"))),
        }
    }
    opts.platform = platform.ok_or_else(|| CliError::Usage("specify ios, android or macos".into()))?;
    if opts.platform == Platform::Macos && opts.device.is_some() {
        return Err(CliError::Usage("macOS runs on this Mac and does not accept --device".into()));
    }
    Ok(opts)
}

/// The app to build, with every setting decided.
pub struct Project {
    pub package: String,
    /// `target/perk-native/<package>`, where the platform projects are written.
    pub dir: PathBuf,
    /// The crate that holds `perk.toml`.
    pub crate_dir: PathBuf,
    pub mode: Mode,
    /// The name under the icon.
    pub name: String,
    /// The bundle identifier and the application id.
    pub id: String,
    pub version: String,
    pub build: u64,
    /// `[server] login_path`: the screen a `401` opens.
    pub login_path: String,
    /// `[native] accent`, as written.
    pub accent: Option<String>,
    /// `[native] icon`: the PNG's bytes.
    pub icon: Option<Vec<u8>>,
    /// `screens.json`, as the compiler wrote it.
    pub screens: String,
    pub config: FileConfig,
}

fn needs_backend(v:&serde_json::Value)->bool {
    match v {
        serde_json::Value::Array(a)=>a.iter().any(needs_backend),
        serde_json::Value::Object(m)=>{
            v["effect"]=="command" || v["effect"]=="upload" || v["effect"]=="refresh" || v["source"].is_string()
                || v["status"].is_string() && v["path"].as_str().is_some_and(|p|!p.is_empty())
                || v["widget"].is_string() && (v["attrs"].get("action").is_some() || v["attrs"].get("command").is_some()
                    || matches!(v["widget"].as_str(),Some("Download"|"Purchase"|"RestorePurchases")))
                || m.values().any(needs_backend)
        }
        _=>false
    }
}

impl Project {
    /// `perk.json`: what the runtime reads beside the screens.
    pub fn settings(&self, server: &str) -> String {
        let mut settings = serde_json::json!({
            "server": server,
            "version": self.version,
            "login_path": self.login_path,
            "dev": self.mode == Mode::Run,
        });
        if server.is_empty() {settings.as_object_mut().unwrap().remove("server");settings["local"]=true.into();}
        if let Some(accent) = &self.accent {
            settings["accent"] = serde_json::Value::from(accent.as_str());
        }
        // Only public settings belong in the bundle, never the signing configuration.
        let n = &self.config.native;
        if n.installation_id { settings["installation_id"] = serde_json::json!(true); }
        if !n.themes.is_empty() { settings["themes"] = serde_json::json!(n.themes); }
        if !n.tabs.is_empty() { settings["tabs"] = serde_json::json!(n.tabs); }
        if !n.link_hosts.is_empty() { settings["link_hosts"] = serde_json::json!(n.link_hosts); }
        for (key, value) in [("auth_start", &n.auth_start), ("auth_finish", &n.auth_finish),
                             ("auth_callback", &n.auth_callback), ("push_action", &n.push_action)] {
            if let Some(value) = value { settings[key] = serde_json::json!(value); }
        }
        format!("{settings}\n")
    }

    /// The port `perk dev` listens on, from `[server] addr`.
    pub fn dev_port(&self) -> Result<u16, String> {
        let addr = &self.config.server.addr;
        addr.rsplit(':').next().and_then(|p| p.parse().ok()).ok_or_else(|| format!("`[server] addr` in perk.toml is `{addr}`, which has no port"))
    }

    /// Where a released app finds its server: `[native] server`, which
    /// must be `https`.
    pub fn release_server(&self) -> Result<String, String> {
        let Some(server) = &self.config.native.server else {
            let manifest:serde_json::Value=serde_json::from_str(&self.screens).map_err(|e|e.to_string())?;
            let n=&self.config.native;
            if manifest["screens"].as_array().is_some_and(|v|!v.is_empty()) && n.auth_start.is_none()
                && n.push_action.is_none() && !n.installation_id && !needs_backend(&manifest) {
                return Ok(String::new());
            }
            return Err("`[native] server` is not set in perk.toml. It is where the released app finds your server, such as \"https://example.com\"".into());
        };
        if !server.starts_with("https://") {
            return Err(format!("`[native] server` in perk.toml is `{server}`. A released app only talks to an `https://` server"));
        }
        Ok(server.trim_end_matches('/').to_owned())
    }
}

/// `hello-world` as `Hello world`: what goes under the icon when
/// `[native] name` is not set.
fn default_name(package: &str) -> String {
    let spaced = package.replace(['-', '_'], " ");
    let mut chars = spaced.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "App".into(),
    }
}

/// An id for a debug app when `[native] id` is not set. A store never
/// sees it.
fn default_id(package: &str) -> String {
    let mut part: String = package.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    if !part.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) {
        part.insert_str(0, "app");
    }
    format!("dev.perk.{part}")
}

/// A PNG's width and height, and whether it has transparency.
fn png_info(bytes: &[u8]) -> Option<(u32, u32, bool)> {
    if bytes.len() < 26 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let number = |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    // Colour types 4 and 6 carry an alpha channel.
    Some((number(16), number(20), matches!(bytes[25], 4 | 6)))
}

/// Builds the app's crate, and returns the `screens.json` its build script
/// wrote.
fn build_screens(ws: &Workspace, mode: Mode, flags: &[String]) -> Result<String, String> {
    let mut command = Command::new("cargo");
    command.args(["build", "-p", &ws.package, "--message-format=json-render-diagnostics"]).args(flags);
    match mode {
        // The same build `perk dev` makes, so neither rebuilds the other's.
        Mode::Run => {
            command.env("PERK_DEV", "1");
        }
        Mode::Build => {
            command.arg("--release");
        }
    }
    let mut child = command.stdout(Stdio::piped()).spawn().map_err(|e| format!("running cargo: {e}"))?;
    let mut scripts: Vec<(String, PathBuf)> = Vec::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok) {
        let Ok(message) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
        if message["reason"] == "build-script-executed"
            && let (Some(id), Some(out)) = (message["package_id"].as_str(), message["out_dir"].as_str())
        {
            scripts.push((id.to_owned(), PathBuf::from(out)));
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("`{}` did not build", ws.package));
    }
    // Cargo names a package by where it is: `path+file:///app#0.1.0`, or
    // `app 0.1.0 (path+file:///app)` before Cargo 1.77.
    let home = format!("file://{}", ws.dir().display());
    let ours = |id: &str| id.contains(&format!("{home}#")) || id.ends_with(&format!("{home})")) || id.ends_with(&home);
    let with_screens: Vec<&(String, PathBuf)> = scripts.iter().filter(|(_, out)| out.join(perk_compiler::NATIVE_SCREENS).is_file()).collect();
    let found = with_screens.iter().find(|(id, _)| ours(id)).or(if with_screens.len() == 1 { with_screens.first() } else { None });
    let Some((_, out)) = found else {
        return Err(format!("`{}` built, and its build script wrote no screens. Its build.rs should call `perk_compiler::build_script()`", ws.package));
    };
    let path = out.join(perk_compiler::NATIVE_SCREENS);
    let screens = std::fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    let parsed: serde_json::Value = serde_json::from_str(&screens).map_err(|e| format!("{}: {e}", path.display()))?;
    if parsed["screens"].as_array().is_none_or(Vec::is_empty) {
        return Err(format!(
            "`{}` has no phone screens. Add one beside a page, such as src/routes/index.native.perk:\n\n    <Screen title=\"Hello\">\n      <Text>Hello from Perk.</Text>\n    </Screen>\n",
            ws.package
        ));
    }
    if !parsed["screens"].as_array().is_some_and(|list| list.iter().any(|s| s["path"] == "/")) {
        return Err(format!("`{}` has no screen at `/`, which is where the app opens. Add src/routes/index.native.perk", ws.package));
    }
    Ok(screens)
}

/// Everything about the app but its screens, which are built once the
/// settings are known to be usable.
fn project(ws: &Workspace, mode: Mode, platform: Platform) -> Result<Project, String> {
    let config = ws.config()?;
    let native = &config.native;
    let id = match (&native.id, mode) {
        (Some(id), _) => id.clone(),
        (None, Mode::Run) => default_id(&ws.package),
        (None, Mode::Build) => {
            return Err("`[native] id` is not set in perk.toml. Use a stable application identifier such as \"com.example.todos\", and keep it unchanged once the app is published".into());
        }
    };
    let mut icon = None;
    if let Some(path) = &native.icon {
        let path = ws.dir().join(path);
        let bytes = std::fs::read(&path).map_err(|e| format!("`[native] icon` in perk.toml is {}: {e}", path.display()))?;
        match png_info(&bytes) {
            // The App Store refuses an icon with transparency.
            Some((1024, 1024, true)) if platform == Platform::Ios && mode == Mode::Build => {
                return Err(format!("`[native] icon` in perk.toml is {}, which has transparency. The App Store refuses an icon that is not opaque", path.display()));
            }
            Some((1024, 1024, _)) => {}
            Some((w, h, _)) => return Err(format!("`[native] icon` in perk.toml is {}, which is {w} by {h}. The stores take a PNG of 1024 by 1024", path.display())),
            None => return Err(format!("`[native] icon` in perk.toml is {}, which is not a PNG", path.display())),
        }
        icon = Some(bytes);
    }
    Ok(Project {
        package: ws.package.clone(),
        dir: ws.target.join("perk-native").join(&ws.package),
        crate_dir: ws.dir().to_owned(),
        mode,
        name: native.name.clone().unwrap_or_else(|| default_name(&ws.package)),
        id,
        version: native.version.clone(),
        build: native.build,
        login_path: config.server.login_path.clone(),
        accent: native.accent.clone(),
        icon,
        screens: String::new(),
        config,
    })
}

fn go(mode: Mode, args: Vec<String>) -> Result<(), CliError> {
    let opts = parse(mode, args)?;
    let ws = cargo::app(opts.package.as_deref())?;
    let mut project = project(&ws, mode, opts.platform)?;
    // What is missing is said now, not after a build.
    match opts.platform {
        Platform::Macos => macos::check(&project)?,
        Platform::Ios => ios::check(&project)?,
        Platform::Android => android::check(&project)?,
    }
    status(&format!("building `{}`", ws.package));
    project.screens = build_screens(&ws, mode, &opts.cargo_flags)?;
    if mode == Mode::Build {project.release_server()?;}
    match (mode, opts.platform) {
        (Mode::Run, Platform::Macos) => macos::run(&project)?,
        (Mode::Build, Platform::Macos) => {
            let app = macos::build(&project)?;
            status(&format!("wrote {} (ad hoc signed for local use)", app.display()));
        }
        (Mode::Run, Platform::Ios) => ios::run(&project, opts.device.as_deref())?,
        (Mode::Run, Platform::Android) => android::run(&project, opts.device.as_deref())?,
        (Mode::Build, Platform::Ios) => {
            let ipa = ios::build(&project)?;
            status(&format!("wrote {}", ipa.display()));
            eprintln!("\nUpload it with Transporter, or with Xcode's Organizer, to App Store Connect.");
        }
        (Mode::Build, Platform::Android) => {
            let aab = android::build(&project)?;
            status(&format!("wrote {}", aab.display()));
            eprintln!("\nUpload it to a release in the Google Play Console.");
        }
    }
    if mode == Mode::Run {
        serve(&ws, &project, opts.start_dev)?;
    }
    Ok(())
}

/// The debug app is open. It needs `perk dev` behind it.
fn serve(ws: &Workspace, project: &Project, start: bool) -> Result<(), CliError> {
    let addr = &project.config.server.addr;
    let listening = addr.to_socket_addrs().ok().and_then(|mut a| a.next()).is_some_and(|a| TcpStream::connect_timeout(&a, Duration::from_millis(400)).is_ok());
    if listening {
        status(&format!("the app is using the server already on http://{addr}"));
        return Ok(());
    }
    if !start {
        status(&format!("the app is waiting for its server. Start it with `perk dev -p {}`", ws.package));
        return Ok(());
    }
    status("starting `perk dev`. Save a screen and the app draws it again");
    crate::dev::main(vec!["-p".into(), ws.package.clone()])
}

// What follows is shared by the two platforms.

/// One line saying what is happening, in the style of `perk dev`.
pub fn status(message: &str) {
    eprintln!("\x1b[32mperk\x1b[0m native: {message}");
}

/// Writes a file, unless it already holds exactly this. Xcode and Gradle
/// rebuild what changed, so a file that did not change is left alone.
pub fn write(path: &Path, contents: &[u8]) -> Result<(), String> {
    if std::fs::read(path).is_ok_and(|old| old == contents) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("creating {}: {e}", parent.display()))?;
    }
    std::fs::write(path, contents).map_err(|e| format!("writing {}: {e}", path.display()))
}

/// Makes `dir` hold exactly `files`. A file an older `perk` wrote there is
/// removed, so it is not compiled into the app.
pub fn sync(dir: &Path, files: &[(&str, &str)]) -> Result<(), String> {
    for (name, contents) in files {
        write(&dir.join(name), contents.as_bytes())?;
    }
    for entry in std::fs::read_dir(dir).map_err(|e| format!("reading {}: {e}", dir.display()))?.filter_map(Result::ok) {
        let name = entry.file_name();
        if entry.path().is_file() && !files.iter().any(|(n, _)| name == *n) {
            std::fs::remove_file(entry.path()).map_err(|e| format!("removing {}: {e}", entry.path().display()))?;
        }
    }
    Ok(())
}

/// Removes a file `perk native` wrote on an earlier run and no longer wants.
pub fn remove(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("removing {}: {e}", path.display())),
    }
}

/// Fills a template's `{{name}}` placeholders.
pub fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = template.to_owned();
    for (name, value) in values {
        out = out.replace(&format!("{{{{{name}}}}}"), value);
    }
    out
}

/// Runs a tool and lets it write to the terminal. `what` names the step
/// when it fails.
pub fn tool(command: &mut Command, what: &str) -> Result<(), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let status = command.status().map_err(|e| format!("{what}: running `{program}`: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("{what} failed ({status})")) }
}

/// Runs a tool and returns what it printed, or `None` when it is missing
/// or failed.
pub fn output(command: &mut Command) -> Option<String> {
    let out = command.stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

// `perk native doctor`.

/// One line of the doctor's report.
pub struct Check {
    pub ok: bool,
    pub line: String,
    /// What to do about it, when it is not ok.
    pub fix: Option<String>,
}

impl Check {
    pub fn ok(line: impl Into<String>) -> Check {
        Check { ok: true, line: line.into(), fix: None }
    }

    pub fn missing(line: impl Into<String>, fix: impl Into<String>) -> Check {
        Check { ok: false, line: line.into(), fix: Some(fix.into()) }
    }
}

fn doctor(args: Vec<String>) -> Result<(), CliError> {
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => return Err(CliError::Help),
        Some(other) => return Err(CliError::Usage(format!("unexpected argument `{other}`"))),
        None => {}
    }
    let mut ready = Vec::new();
    for (name, platform, checks) in [("iOS", "ios", ios::doctor()), ("Android", "android", android::doctor()), ("macOS", "macos", macos::doctor())] {
        eprintln!("{name}");
        for check in &checks {
            let mark = if check.ok { "\x1b[32m     ok\x1b[0m" } else { "\x1b[31mmissing\x1b[0m" };
            eprintln!("{mark} {}", check.line);
            if let Some(fix) = &check.fix {
                for line in fix.lines() {
                    eprintln!("        {line}");
                }
            }
        }
        eprintln!();
        if checks.iter().all(|c| c.ok) {
            ready.push(platform);
        }
    }
    if ready.is_empty() {
        return Err(CliError::Failed("no native platform is ready. Fix the missing tools above and run `perk native doctor` again".into()));
    }
    for platform in ready {
        eprintln!("Ready for `perk native run {platform}`.");
    }
    Ok(())
}

#[cfg(test)]
impl Project {
    /// An app to generate projects from in tests, written under a
    /// directory of its own in the system's temporary directory.
    pub fn sample(test: &str, mode: Mode) -> Project {
        let mut config = FileConfig::default();
        config.server.addr = "127.0.0.1:3011".into();
        config.native.server = Some("https://todos.example.com".into());
        Project {
            package: "todos".into(),
            dir: std::env::temp_dir().join(format!("perk-native-test-{}-{test}", std::process::id())),
            crate_dir: PathBuf::from("."),
            mode,
            name: "Dan's \"Todos\" & <more>".into(),
            id: "com.example.todos".into(),
            version: "2.1.0".into(),
            build: 42,
            login_path: "/sign-in".into(),
            accent: Some("#2b6cb0".into()),
            icon: None,
            screens: "{\"v\":1,\"screens\":[]}\n".into(),
            config,
        }
    }

    /// Every file under the project's directory, as `(relative path, bytes)`.
    pub fn written(&self) -> Vec<(String, Vec<u8>)> {
        fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, Vec<u8>)>) {
            for entry in std::fs::read_dir(dir).unwrap().map(Result::unwrap) {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, root, out);
                } else {
                    out.push((path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read(&path).unwrap()));
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.dir, &self.dir, &mut out);
        out.sort();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_collections_do_not_need_a_release_server() {
        let mut p=Project::sample("pocket", Mode::Build);
        p.config.native.server=None;
        p.screens=r#"{"v":1,"screens":[{"document":{"storage":{"collections":[{"name":"notes","status":"state","path":""}]},"functions":{"save":{"steps":[{"effect":"put"}]}}}}]}"#.into();
        assert_eq!(p.release_server().as_deref(),Ok(""));
        assert_eq!(serde_json::from_str::<serde_json::Value>(&p.settings("")).unwrap()["local"],true);
        p.screens=p.screens.replace("put","command");
        assert!(p.release_server().is_err());
    }

    #[test]
    fn settings_say_where_the_server_is() {
        let run = Project::sample("settings", Mode::Run);
        assert_eq!(run.dev_port(), Ok(3011));
        let settings: serde_json::Value = serde_json::from_str(&run.settings("http://127.0.0.1:3011")).unwrap();
        assert_eq!(settings, serde_json::json!({"server": "http://127.0.0.1:3011", "version": "2.1.0", "login_path": "/sign-in", "dev": true, "accent": "#2b6cb0"}));

        let mut build = Project::sample("settings", Mode::Build);
        assert_eq!(build.release_server().as_deref(), Ok("https://todos.example.com"));
        let settings: serde_json::Value = serde_json::from_str(&build.settings("https://todos.example.com")).unwrap();
        assert_eq!(settings["dev"], false);
        // A released app never talks to a server without TLS.
        build.config.native.server = Some("http://todos.example.com".into());
        assert!(build.release_server().unwrap_err().contains("https://"));
        build.config.native.server = None;
        assert!(build.release_server().unwrap_err().contains("`[native] server` is not set"));
    }

    #[test]
    fn installation_id_is_opt_in_and_the_bundle_has_no_identifier() {
        let mut project = Project::sample("installation", Mode::Run);
        assert!(!project.settings("https://example.org").contains("installation_id"));
        project.config = FileConfig::parse("[native]\ninstallation_id = true", "perk.toml").unwrap();
        let bundle: serde_json::Value = serde_json::from_str(&project.settings("https://example.org")).unwrap();
        assert_eq!(bundle["installation_id"], true);
    }

    #[test]
    fn a_synced_directory_holds_only_what_was_asked_for() {
        let dir = std::env::temp_dir().join(format!("perk-native-test-{}-sync", std::process::id()));
        write(&dir.join("Old.swift"), b"left by an older perk").unwrap();
        sync(&dir, &[("A.swift", "a"), ("B.swift", "b")]).unwrap();
        let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["A.swift", "B.swift"]);
        // A file that already holds the same bytes is not written again.
        let before = std::fs::metadata(dir.join("A.swift")).unwrap().modified().unwrap();
        std::thread::sleep(Duration::from_millis(20));
        sync(&dir, &[("A.swift", "a"), ("B.swift", "b2")]).unwrap();
        assert_eq!(std::fs::metadata(dir.join("A.swift")).unwrap().modified().unwrap(), before);
        assert_eq!(std::fs::read(dir.join("B.swift")).unwrap(), b"b2");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn names_and_ids_come_from_the_package() {
        assert_eq!(default_name("hello"), "Hello");
        assert_eq!(default_name("account-demo"), "Account demo");
        assert_eq!(default_id("hello"), "dev.perk.hello");
        assert_eq!(default_id("account-demo"), "dev.perk.accountdemo");
        assert_eq!(default_id("2048_game"), "dev.perk.app2048game");
    }

    #[test]
    fn templates_are_filled() {
        assert_eq!(fill("id = \"{{id}}\"; v = {{build}}; {{id}}", &[("id", "com.example.app"), ("build", "7")]), "id = \"com.example.app\"; v = 7; com.example.app");
    }

    #[test]
    fn a_png_says_its_size_and_whether_it_is_opaque() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&1024u32.to_be_bytes());
        png.extend_from_slice(&512u32.to_be_bytes());
        png.extend_from_slice(&[8, 2, 0, 0, 0]);
        assert_eq!(png_info(&png), Some((1024, 512, false)));
        png[25] = 6;
        assert_eq!(png_info(&png), Some((1024, 512, true)));
        assert_eq!(png_info(b"GIF89a"), None);
        assert_eq!(png_info(&png[..20]), None);
    }

    #[test]
    fn the_command_line_is_read() {
        let args = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let mac = parse(Mode::Run, args(&["macos", "-p", "hello", "--no-dev", "--offline"])).ok().unwrap();
        assert_eq!((mac.platform, mac.package.as_deref(), mac.start_dev), (Platform::Macos, Some("hello"), false));
        assert_eq!(mac.cargo_flags, ["--offline"]);
        assert!(parse(Mode::Run, args(&["macos", "--device", "Mac"])).is_err());
        let release = parse(Mode::Build, args(&["macos", "-p", "hello", "--offline"])).ok().unwrap();
        assert_eq!((release.platform, release.package.as_deref()), (Platform::Macos, Some("hello")));
        assert!(parse(Mode::Build, args(&["macos", "--no-dev"])).is_err());
        let run = parse(Mode::Run, args(&["android", "-p", "todos", "--device", "Pixel", "--no-dev"])).ok().unwrap();
        assert_eq!((run.platform, run.package.as_deref(), run.device.as_deref(), run.start_dev), (Platform::Android, Some("todos"), Some("Pixel"), false));
        assert!(matches!(parse(Mode::Run, args(&[])), Err(CliError::Usage(_))));
        assert!(matches!(parse(Mode::Run, args(&["windows"])), Err(CliError::Usage(_))));
        assert!(matches!(parse(Mode::Run, args(&["ios", "android"])), Err(CliError::Usage(_))));
        // A release build goes to a store, not to a device.
        assert!(matches!(parse(Mode::Build, args(&["ios", "--device", "x"])), Err(CliError::Usage(_))));
        assert!(matches!(parse(Mode::Build, args(&["ios", "--help"])), Err(CliError::Help)));
    }
}
