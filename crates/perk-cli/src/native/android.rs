//! The Android half of `perk native`: writes a Gradle project, and drives
//! its Gradle wrapper, `adb` and the emulator.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::{Check, Mode, Project, files, fill, output, remove, status, sync, tool, write};

/// The Android version the app is compiled against. The template's
/// `compileSdk` says the same.
const PLATFORM: &str = "android-36";
/// The oldest build tools that can build for [`PLATFORM`].
const BUILD_TOOLS: u32 = 36;
/// The oldest JDK that runs the Android Gradle plugin.
const JDK: u32 = 17;

/// The environment variables `build android` reads the passwords from.
const KEYSTORE_PASSWORD: &str = "PERK_ANDROID_KEYSTORE_PASSWORD";
const KEY_PASSWORD: &str = "PERK_ANDROID_KEY_PASSWORD";

/// Text in an Android string resource.
fn resource(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (i, c) in text.chars().enumerate() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\'' => out.push_str("\\'"),
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            // At the start, these would make it a reference to a resource.
            '@' | '?' if i == 0 => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

/// A value in a `.properties` file: `local.properties` holds the SDK's path.
fn property(text: &str) -> String {
    text.replace('\\', "\\\\").replace(':', "\\:")
}

/// Writes the Gradle project and returns its directory.
pub(super) fn generate(project: &Project, server: &str, sdk: &Path) -> Result<PathBuf, String> {
    let extensions = super::extensions::Extensions::prepare(project, super::extensions::Target::Android)?;
    let root = project.dir.join("android");
    write(&root.join("settings.gradle.kts"), files::ANDROID_SETTINGS.as_bytes())?;
    write(&root.join("build.gradle.kts"), files::ANDROID_ROOT_BUILD.as_bytes())?;
    write(&root.join("gradle.properties"), files::ANDROID_PROPERTIES.as_bytes())?;
    write(&root.join("local.properties"), format!("sdk.dir={}\n", property(&sdk.to_string_lossy())).as_bytes())?;
    write(&root.join("gradlew"), files::GRADLEW.as_bytes())?;
    write(&root.join("gradlew.bat"), files::GRADLEW_BAT.as_bytes())?;
    write(&root.join("gradle/wrapper/gradle-wrapper.jar"), files::GRADLE_WRAPPER_JAR)?;
    write(&root.join("gradle/wrapper/gradle-wrapper.properties"), files::GRADLE_WRAPPER_PROPERTIES.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(root.join("gradlew"), std::fs::Permissions::from_mode(0o755)).map_err(|e| format!("making gradlew runnable: {e}"))?;
    }

    let app = root.join("app");
    let web = super::web::Web::prepare(project, &app.join("src/main/assets/web"))?;
    let template = super::web::optional(files::ANDROID_APP_BUILD, web.enabled, "androidx.webkit:");
    let template = super::web::optional(&template, web.store, "com.android.billingclient:");
    let push = project.config.native.push_action.is_some();
    let template = super::web::optional(&template, push, "firebase-messaging:");
    let build = project.build.to_string();
    write(&app.join("build.gradle.kts"), fill(&template, &[("id", &project.id), ("build", &build), ("version", &project.version)]).as_bytes())?;

    let main = app.join("src/main");
    let icon = if project.icon.is_some() { "\n        android:icon=\"@mipmap/perk_icon\"" } else { "" };
    let manifest = super::delivery::manifest(project, icon);
    let mut permissions = extensions.permissions.clone();
    if web.location && !permissions.contains("android.permission.ACCESS_COARSE_LOCATION") {
        permissions.push_str(r#"<uses-permission android:name="android.permission.ACCESS_COARSE_LOCATION"/>"#);
    }
    let mut services = String::new();
    let mut permission = |name:&str| {
        let key=format!("android.permission.{name}");
        if !permissions.contains(&format!("{key}\"")) && !manifest.contains(&format!("{key}\"")) {
            permissions.push_str(&format!(r#"<uses-permission android:name="{key}" />"#));
        }
    };
    if web.biometric { permission("USE_BIOMETRIC"); }
    if web.reminders {
        permission("POST_NOTIFICATIONS");
        services.push_str(r#"<receiver android:name="dev.perk.ui.ReminderReceiver" android:exported="false" />"#);
    }
    if web.tracking || web.audio || web.transfers { permission("FOREGROUND_SERVICE"); }
    if web.transfers {
        permission("FOREGROUND_SERVICE_DATA_SYNC");
        services.push_str(r#"<service android:name="dev.perk.ui.PerkTransferService" android:exported="false" android:foregroundServiceType="dataSync"/>"#);
    }
    if web.tracking || web.audio {
        let mut types=vec![];
        if web.audio {permission("FOREGROUND_SERVICE_MEDIA_PLAYBACK"); types.push("mediaPlayback");}
        if web.tracking {permission("FOREGROUND_SERVICE_LOCATION"); types.push("location");}
        services.push_str(&format!(r#"<service android:name="dev.perk.ui.PerkSessionService" android:exported="false" android:foregroundServiceType="{}"/>"#,types.join("|")));
    }
    let mut manifest = manifest.replace("{{extensionPermissions}}", &permissions).replace("</application>", &format!("{services}</application>"));
    if web.reminders && !manifest.contains("android:launchMode") {
        manifest = manifest.replace("<activity",r#"<activity android:launchMode="singleTop""#);
    }
    let paths = main.join("res/xml/perk_camera.xml");
    let manifest = if web.camera {
        write(&paths, br#"<paths><cache-path name="capture" path="perk-camera/" /></paths>"#)?;
        manifest.replace("</application>", r#"    <provider android:name="androidx.core.content.FileProvider"
            android:authorities="${applicationId}.perk.camera" android:exported="false"
            android:grantUriPermissions="true">
            <meta-data android:name="android.support.FILE_PROVIDER_PATHS" android:resource="@xml/perk_camera" />
        </provider>
    </application>"#)
    } else {
        remove(&paths)?;
        manifest
    };
    write(&main.join("AndroidManifest.xml"), manifest.as_bytes())?;
    super::delivery::messaging(project, &main.join("res/values/perk_messaging.xml"))?;
    write(&main.join("assets/perk.json"), project.settings(server).as_bytes())?;
    write(&main.join("assets/screens.json"), project.screens.as_bytes())?;
    let mut core = files::ANDROID_CORE.to_vec();
    let mut ui = files::ANDROID_UI.to_vec();
    let launch;
    if push {
        ui.extend_from_slice(files::ANDROID_PUSH);
    } else if let Some((_, source)) = ui.iter_mut().find(|(name, _)| *name == "PerkApp.kt") {
        launch = super::web::optional(source, false, "InstallPush(app)");
        *source = &launch;
    }
    let widgets;
    extensions.install(&mut ui);
    if web.enabled {
        core.extend_from_slice(files::ANDROID_WEB_CORE);
        ui.extend_from_slice(files::ANDROID_WEB_UI);
    }
    if web.maps {ui.extend_from_slice(files::ANDROID_MAP);}
    if web.downloads { ui.extend_from_slice(files::ANDROID_DOWNLOAD); }
    if web.store { ui.extend_from_slice(files::ANDROID_STORE); }
    if let Some((_, source)) = ui.iter_mut().find(|(name, _)| *name == "Widgets.kt") {
        let base = super::web::optional(source, web.maps, "MapWidget(");
        let selected = super::web::optional(&base, web.enabled, "WebWidget(");
        let selected = super::web::optional(&selected, web.downloads, "DownloadWidget(");
        widgets = super::web::optional(&selected, web.store, "PurchaseWidget(");
        *source = &widgets;
    }
    sync(&main.join("kotlin/dev/perk/core"), &core)?;
    sync(&main.join("kotlin/dev/perk/ui"), &ui)?;

    let res = main.join("res");
    write(&res.join("values/strings.xml"), fill(files::ANDROID_STRINGS, &[("name", &resource(&project.name))]).as_bytes())?;
    write(&res.join("values/themes.xml"), files::ANDROID_THEMES.as_bytes())?;
    write(&res.join("values-night/themes.xml"), files::ANDROID_THEMES_NIGHT.as_bytes())?;
    write(&res.join("xml/perk_no_backup.xml"), files::ANDROID_NO_BACKUP.as_bytes())?;
    match &project.icon {
        Some(png) => {
            write(&res.join("drawable-nodpi/perk_icon.png"), png)?;
            write(&res.join("mipmap-anydpi/perk_icon.xml"), files::ANDROID_ICON.as_bytes())?;
        }
        None => {
            remove(&res.join("drawable-nodpi/perk_icon.png"))?;
            remove(&res.join("mipmap-anydpi/perk_icon.xml"))?;
        }
    }

    // Only a debug app may talk to a server without TLS, and only to one
    // on the machine that built it.
    let debug = app.join("src/debug");
    write(&debug.join("AndroidManifest.xml"), files::ANDROID_MANIFEST_DEBUG.as_bytes())?;
    write(&debug.join("res/xml/perk_network.xml"), files::ANDROID_NETWORK_DEBUG.as_bytes())?;
    Ok(root)
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)
}

fn exe(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_owned() }
}

/// `JAVA_VERSION="21.0.6"` in a JDK's `release` file, as `21`. Java 8 and
/// older wrote `1.8.0`.
fn jdk_major(release: &str) -> Option<u32> {
    let version = release.lines().find_map(|l| l.strip_prefix("JAVA_VERSION="))?.trim().trim_matches('"');
    let mut parts = version.split(['.', '-', '+']).map(|p| p.parse::<u32>().ok());
    match parts.next()?? {
        1 => parts.next()?,
        major => Some(major),
    }
}

/// A JDK and its major version.
struct Jdk {
    home: PathBuf,
    version: u32,
}

/// Every JDK this machine has where one is usually found, best guess first.
fn jdks() -> Vec<Jdk> {
    let mut places: Vec<PathBuf> = Vec::new();
    if let Some(home) = std::env::var_os("JAVA_HOME").filter(|h| !h.is_empty()) {
        places.push(home.into());
    }
    if cfg!(target_os = "macos") {
        if let Some(found) = output(Command::new("/usr/libexec/java_home").args(["-v", "17+"])) {
            places.push(found.trim().into());
        }
        places.push("/Applications/Android Studio.app/Contents/jbr/Contents/Home".into());
        if let Some(home) = home() {
            places.push(home.join("Applications/Android Studio.app/Contents/jbr/Contents/Home"));
        }
    } else if let Some(home) = home() {
        places.push("/opt/android-studio/jbr".into());
        places.push(home.join("android-studio/jbr"));
    }
    // Whatever `java` is on the PATH says where it lives.
    let mut java = Command::new("java");
    java.args(["-XshowSettings:properties", "-version"]).stdin(Stdio::null());
    if let Ok(out) = java.output() {
        let text = format!("{}{}", String::from_utf8_lossy(&out.stderr), String::from_utf8_lossy(&out.stdout));
        if let Some(found) = text.lines().find_map(|l| l.trim().strip_prefix("java.home = ")) {
            places.push(found.trim().into());
        }
    }
    places
        .into_iter()
        .filter(|home| home.join("bin").join(exe("java")).is_file())
        .filter_map(|home| {
            let version = jdk_major(&std::fs::read_to_string(home.join("release")).ok()?)?;
            Some(Jdk { home, version })
        })
        .collect()
}

fn jdk() -> Result<Jdk, String> {
    let all = jdks();
    let newest = all.iter().map(|j| j.version).max();
    match all.into_iter().find(|j| j.version >= JDK) {
        Some(jdk) => Ok(jdk),
        None => Err(match newest {
            Some(version) => format!("the newest JDK found is Java {version}, and an Android build needs Java {JDK} or newer. Install one, or Android Studio, which brings its own; or point JAVA_HOME at one"),
            None => format!("no JDK was found, and an Android build needs Java {JDK} or newer. Install one, or Android Studio, which brings its own; or point JAVA_HOME at one"),
        }),
    }
}

/// The Android SDK: where the environment says, else where Android Studio
/// puts it.
fn sdk() -> Result<PathBuf, String> {
    let mut places: Vec<PathBuf> = ["ANDROID_HOME", "ANDROID_SDK_ROOT"].iter().filter_map(|name| std::env::var_os(name).filter(|v| !v.is_empty())).map(PathBuf::from).collect();
    if let Some(home) = home() {
        places.push(home.join("Library/Android/sdk"));
        places.push(home.join("Android/Sdk"));
        places.push(home.join("AppData/Local/Android/Sdk"));
    }
    places
        .into_iter()
        .find(|sdk| sdk.join("platforms").is_dir() || sdk.join("platform-tools").is_dir() || sdk.join("cmdline-tools").is_dir())
        .ok_or_else(|| "the Android SDK was not found. Install Android Studio, which brings it, or point ANDROID_HOME at one".to_owned())
}

/// `36.1.0` as `[36, 1, 0]`. A preview such as `37.0.0-rc1` is skipped.
fn tools_version(name: &str) -> Option<Vec<u32>> {
    name.split('.').map(|p| p.parse().ok()).collect()
}

/// The newest installed build tools that can build the app. With none,
/// Gradle downloads the version it prefers.
fn build_tools(sdk: &Path) -> Option<String> {
    let names = std::fs::read_dir(sdk.join("build-tools")).ok()?.filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().into_owned());
    newest_tools(names)
}

fn newest_tools(names: impl Iterator<Item = String>) -> Option<String> {
    names.filter_map(|name| Some((tools_version(&name)?, name))).filter(|(version, _)| version.first().is_some_and(|major| *major >= BUILD_TOOLS)).max().map(|(_, name)| name)
}

struct Tools {
    jdk: Jdk,
    sdk: PathBuf,
}

impl Tools {
    fn find() -> Result<Tools, String> {
        Ok(Tools { jdk: jdk()?, sdk: sdk()? })
    }

    fn adb(&self) -> Command {
        Command::new(self.sdk.join("platform-tools").join(exe("adb")))
    }

    /// The project's Gradle wrapper, which downloads the Gradle it names
    /// the first time and checks it against its checksum.
    fn gradle(&self, root: &Path) -> Command {
        let mut command = if cfg!(windows) { Command::new(root.join("gradlew.bat")) } else { Command::new(root.join("gradlew")) };
        command.current_dir(root).env("JAVA_HOME", &self.jdk.home).env("ANDROID_HOME", &self.sdk).env_remove("ANDROID_SDK_ROOT").args(["--console=plain", "-q"]);
        if let Some(tools) = build_tools(&self.sdk) {
            command.arg(format!("-Pperk.buildTools={tools}"));
        }
        command
    }
}

/// The serials in `adb devices` that are ready.
fn connected(adb_devices: &str) -> Vec<String> {
    adb_devices.lines().skip(1).filter_map(|line| line.split_once('\t')).filter(|(_, state)| state.trim() == "device").map(|(serial, _)| serial.to_owned()).collect()
}

fn devices(tools: &Tools) -> Vec<String> {
    output(tools.adb().arg("devices")).map(|text| connected(&text)).unwrap_or_default()
}

/// The name of the virtual device an emulator is running.
fn avd_name(tools: &Tools, serial: &str) -> Option<String> {
    let text = output(tools.adb().args(["-s", serial, "emu", "avd", "name"]))?;
    text.lines().next().map(|name| name.trim().to_owned()).filter(|name| !name.is_empty())
}

fn avds(tools: &Tools) -> Vec<String> {
    output(Command::new(tools.sdk.join("emulator").join(exe("emulator"))).arg("-list-avds"))
        .map(|text| text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.contains(' ')).map(str::to_owned).collect())
        .unwrap_or_default()
}

fn booted(tools: &Tools, serial: &str) -> bool {
    output(tools.adb().args(["-s", serial, "shell", "getprop", "sys.boot_completed"])).is_some_and(|out| out.trim() == "1")
}

/// Starts a virtual device and waits until Android is up on it.
fn start(tools: &Tools, avd: &str) -> Result<String, String> {
    status(&format!("starting the emulator {avd}"));
    let before = devices(tools);
    let mut command = Command::new(tools.sdk.join("emulator").join(exe("emulator")));
    command.args(["-avd", avd]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Its own process group, so Ctrl-C on `perk` leaves the emulator open.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut emulator = command.spawn().map_err(|e| format!("starting the emulator: {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(300);
    loop {
        if let Some(serial) = devices(tools).into_iter().find(|s| !before.contains(s) && s.starts_with("emulator-"))
            && booted(tools, &serial)
        {
            return Ok(serial);
        }
        if let Ok(Some(exit)) = emulator.try_wait() {
            return Err(format!("the emulator {avd} stopped as it started ({exit}). Open it from Android Studio > Device Manager to see why"));
        }
        if Instant::now() > deadline {
            return Err(format!("the emulator {avd} did not start within five minutes"));
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// The device to run on: the one asked for, else one that is connected,
/// else the first virtual device, which is started.
fn device(tools: &Tools, wanted: Option<&str>) -> Result<String, String> {
    if !tools.sdk.join("platform-tools").join(exe("adb")).is_file() {
        return Err(format!("`adb` is not in the Android SDK at {}. Install \"Android SDK Platform-Tools\" from Android Studio > SDK Manager", tools.sdk.display()));
    }
    // Starts the adb server when it is not running.
    let _ = output(tools.adb().arg("start-server"));
    let ready = devices(tools);
    let virtual_devices = avds(tools);
    let Some(wanted) = wanted else {
        if let Some(first) = ready.first() {
            return Ok(first.clone());
        }
        return match virtual_devices.first() {
            Some(avd) => start(tools, avd),
            None => Err("there is no Android device to run on. Create a virtual device in Android Studio > Device Manager, or plug in a phone with USB debugging on".into()),
        };
    };
    if let Some(serial) = ready.iter().find(|s| *s == wanted || avd_name(tools, s).is_some_and(|name| name == wanted)) {
        return Ok(serial.clone());
    }
    if virtual_devices.iter().any(|avd| avd == wanted) {
        return start(tools, wanted);
    }
    let known: Vec<&str> = ready.iter().chain(&virtual_devices).map(String::as_str).collect();
    Err(format!("there is no Android device named `{wanted}`. There is: {}", if known.is_empty() { "none".to_owned() } else { known.join(", ") }))
}

/// Installs the app. One already on the device that cannot be updated,
/// because it was signed with another key or is a newer build, is replaced.
fn install(install: &mut Command, uninstall: &mut Command, apk: &Path) -> Result<(), String> {
    let attempt = |install: &mut Command| -> Result<Result<(), String>, String> {
        let out = install.arg(apk).stdin(Stdio::null()).output().map_err(|e| format!("installing the app: running adb: {e}"))?;
        Ok(if out.status.success() { Ok(()) } else { Err(format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)).trim().to_owned()) })
    };
    let mut again = Command::new(install.get_program());
    again.args(install.get_args());
    match attempt(install)? {
        Ok(()) => Ok(()),
        Err(why) if why.contains("INSTALL_FAILED_UPDATE_INCOMPATIBLE") || why.contains("INSTALL_FAILED_VERSION_DOWNGRADE") => {
            status("the app on the device is another build of it, such as a release. Replacing it, which clears its data");
            let _ = output(uninstall);
            attempt(&mut again)?.map_err(|why| format!("installing the app failed:\n{why}"))
        }
        Err(why) => Err(format!("installing the app failed:\n{why}")),
    }
}

pub fn run(project: &Project, wanted: Option<&str>) -> Result<(), String> {
    let tools = Tools::find()?;
    let port = project.dev_port()?;
    let serial = device(&tools, wanted)?;
    let adb = |args: &[&str]| {
        let mut command = tools.adb();
        command.args(["-s", &serial]).args(args);
        command
    };
    // The phone's own port, forwarded to `perk dev` on this machine. It
    // works over USB too. An emulator can also reach this machine directly.
    let forward = format!("tcp:{port}");
    let server = if output(&mut adb(&["reverse", &forward, &forward])).is_some() {
        format!("http://127.0.0.1:{port}")
    } else if serial.starts_with("emulator-") {
        format!("http://10.0.2.2:{port}")
    } else {
        return Err(format!("could not forward port {port} from the phone to this machine (`adb reverse` failed). Check that USB debugging is allowed on the phone"));
    };
    let root = generate(project, &server, &tools.sdk)?;

    let name = avd_name(&tools, &serial).unwrap_or_else(|| serial.clone());
    status(&format!("building the Android app for {name}"));
    tool(tools.gradle(&root).arg(":app:assembleDebug"), "building the Android app")?;
    let apk = root.join("app/build/outputs/apk/debug/app-debug.apk");
    install(&mut adb(&["install", "-r"]), &mut adb(&["uninstall", &project.id]), &apk)?;
    let _ = output(&mut adb(&["shell", "am", "force-stop", &project.id]));
    tool(adb(&["shell", "am", "start", "-n", &format!("{}/dev.perk.ui.PerkActivity", project.id)]).stdout(Stdio::null()), "opening the app")?;
    status(&format!("`{}` is open on {name}", project.name));
    Ok(())
}

/// The keystore that holds the upload key.
fn keystore(project: &Project) -> Result<PathBuf, String> {
    let native = &project.config.native;
    let Some(keystore) = &native.android_keystore else {
        return Err(format!(
            "`[native] android_keystore` is not set in perk.toml. It is the keystore that holds your upload key. Make one once, and keep it and its password safe:\n\n    keytool -genkeypair -v -keystore upload.jks -alias {} -keyalg RSA -keysize 4096 -validity 10000\n\nThen set `android_keystore = \"upload.jks\"`, and keep the file out of version control",
            native.android_key_alias
        ));
    };
    let keystore = project.crate_dir.join(keystore);
    if !keystore.is_file() {
        return Err(format!("`[native] android_keystore` in perk.toml is {}, which is not a file", keystore.display()));
    }
    // Gradle reads the password from the environment. It is not put on a
    // command line or in a file.
    if std::env::var_os(KEYSTORE_PASSWORD).is_none_or(|p| p.is_empty()) {
        return Err(format!("${KEYSTORE_PASSWORD} is not set. It is the password of {}. Set it in the environment, not in a file; set ${KEY_PASSWORD} too when the key has a password of its own", keystore.display()));
    }
    Ok(keystore)
}

/// Says what is missing before anything is built.
pub fn check(project: &Project) -> Result<(), String> {
    if project.mode == Mode::Build {
        // The manifest decides whether an absent server is valid, after compilation.
        if project.config.native.server.is_some() { project.release_server()?; }
        keystore(project)?;
    }
    Tools::find().map(|_| ())
}

/// Builds the signed `.aab` and returns where it is.
pub fn build(project: &Project) -> Result<PathBuf, String> {
    let server = project.release_server()?;
    let keystore = keystore(project)?;
    let tools = Tools::find()?;
    let root = generate(project, &server, &tools.sdk)?;

    status(&format!("building `{}` {} ({}) for Android", project.name, project.version, project.build));
    let mut gradle = tools.gradle(&root);
    gradle.arg(":app:bundleRelease").arg(format!("-Pperk.keystore={}", keystore.display())).arg(format!("-Pperk.keyAlias={}", project.config.native.android_key_alias));
    tool(&mut gradle, "building the Android app")?;

    let made = root.join("app/build/outputs/bundle/release/app-release.aab");
    let aab = project.dir.join(format!("{}.aab", project.package));
    std::fs::copy(&made, &aab).map_err(|e| format!("copying {} to {}: {e}", made.display(), aab.display()))?;
    Ok(aab)
}

pub fn doctor() -> Vec<Check> {
    let mut checks = Vec::new();
    let install = "Install Android Studio from https://developer.android.com/studio and open it once.";
    let jdk = jdk();
    match &jdk {
        Ok(jdk) => checks.push(Check::ok(format!("Java {} ({})", jdk.version, jdk.home.display()))),
        Err(_) => checks.push(Check::missing(format!("a JDK, Java {JDK} or newer"), format!("{install}\nIt brings a JDK. Or install one and point JAVA_HOME at it."))),
    }
    let sdk = match sdk() {
        Ok(sdk) => sdk,
        Err(_) => {
            checks.push(Check::missing("the Android SDK", format!("{install}\nIt brings the SDK. Or point ANDROID_HOME at one.")));
            return checks;
        }
    };
    checks.push(Check::ok(format!("the Android SDK ({})", sdk.display())));
    if sdk.join("platforms").join(PLATFORM).is_dir() {
        checks.push(Check::ok(format!("the Android 16 platform ({PLATFORM})")));
    } else if sdk.join("licenses").is_dir() {
        checks.push(Check::ok(format!("the Android 16 platform ({PLATFORM}): Gradle downloads it on the first build")));
    } else {
        checks.push(Check::missing(format!("the Android 16 platform ({PLATFORM})"), "Add \"Android 16.0\" in Android Studio > SDK Manager."));
    }
    let Ok(jdk) = jdk else { return checks };
    let tools = Tools { jdk, sdk };
    if !tools.sdk.join("platform-tools").join(exe("adb")).is_file() {
        checks.push(Check::missing("adb, which installs the app on a device", "Add \"Android SDK Platform-Tools\" in Android Studio > SDK Manager."));
        return checks;
    }
    checks.push(Check::ok("adb"));
    let phones = devices(&tools);
    let virtual_devices = avds(&tools);
    match (virtual_devices.first(), phones.first()) {
        (Some(avd), _) => checks.push(Check::ok(format!("an emulator ({avd})"))),
        (None, Some(serial)) => checks.push(Check::ok(format!("a connected device ({serial})"))),
        (None, None) => checks.push(Check::missing("a device to run on", "Create a virtual device in Android Studio > Device Manager,\nor plug in a phone with USB debugging on.")),
    }
    checks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_project_is_written_from_the_settings() {
        let mut project = Project::sample("android", Mode::Run);
        project.icon = Some(b"png".to_vec());
        generate(&project, "http://127.0.0.1:3011", Path::new("/opt/android sdk")).unwrap();
        let files = project.written();
        let text = |name: &str| String::from_utf8(files.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("{name} was not written")).1.clone()).unwrap();
        for (name, bytes) in &files {
            let contents = String::from_utf8_lossy(bytes);
            assert!(!contents.contains("{{"), "{name} has a placeholder left in it");
        }
        let build = text("android/app/build.gradle.kts");
        assert!(build.contains(r#"applicationId = "com.example.todos""#) && build.contains("versionCode = 42") && build.contains(r#"versionName = "2.1.0""#), "{build}");
        // The passwords are named, never held.
        assert!(build.contains(r#"System.getenv("PERK_ANDROID_KEYSTORE_PASSWORD")"#));
        assert!(text("android/app/src/main/res/values/strings.xml").contains(r#"<string name="app_name">Dan\'s \"Todos\" &amp; &lt;more&gt;</string>"#));
        assert!(text("android/app/src/main/AndroidManifest.xml").contains(r#"android:icon="@mipmap/perk_icon""#));
        assert_eq!(text("android/app/src/main/res/drawable-nodpi/perk_icon.png"), "png");
        assert_eq!(text("android/local.properties"), "sdk.dir=/opt/android sdk\n");
        assert!(text("android/app/src/main/assets/perk.json").contains(r#""dev":true"#));
        assert_eq!(text("android/app/src/main/assets/screens.json"), project.screens);
        // Plain HTTP is allowed in the debug variant only.
        assert!(text("android/app/src/debug/AndroidManifest.xml").contains("networkSecurityConfig"));
        assert!(!text("android/app/src/main/AndroidManifest.xml").contains("networkSecurityConfig"));
        assert_eq!(files.iter().filter(|(n, _)| n.starts_with("android/app/src/main/kotlin/")).count(), files::ANDROID_CORE.len() + files::ANDROID_UI.len());
        assert!(files.iter().any(|(n, _)| n == "android/gradle/wrapper/gradle-wrapper.jar"));

        project.icon = None;
        generate(&project, "http://127.0.0.1:3011", Path::new("/opt/android sdk")).unwrap();
        let files = project.written();
        assert!(!files.iter().any(|(n, _)| n.contains("perk_icon")), "the old icon was left behind");
        let manifest = String::from_utf8(files.iter().find(|(n, _)| n == "android/app/src/main/AndroidManifest.xml").unwrap().1.clone()).unwrap();
        assert!(!manifest.contains("android:icon"), "{manifest}");
        std::fs::remove_dir_all(&project.dir).unwrap();
    }

    #[test]
    fn a_missing_keystore_or_password_stops_a_release() {
        let mut project = Project::sample("android-keys", Mode::Build);
        assert!(keystore(&project).unwrap_err().contains("`[native] android_keystore` is not set"));
        project.config.native.android_keystore = Some("no-such-file.jks".into());
        assert!(keystore(&project).unwrap_err().contains("is not a file"));
    }

    #[test]
    fn a_name_is_escaped_for_a_string_resource() {
        assert_eq!(resource("Todos"), "Todos");
        assert_eq!(resource(r#"Dan's <"Tasks"> & more\"#), r#"Dan\'s &lt;\"Tasks\"&gt; &amp; more\\"#);
        assert_eq!(resource("@home"), "\\@home");
        assert_eq!(resource("me@home?"), "me@home?");
    }

    #[test]
    fn a_path_is_escaped_for_a_properties_file() {
        assert_eq!(property("/Users/ada/Library/Android/sdk"), "/Users/ada/Library/Android/sdk");
        assert_eq!(property(r"C:\Users\ada\Sdk"), r"C\:\\Users\\ada\\Sdk");
    }

    #[test]
    fn a_jdk_says_its_version() {
        assert_eq!(jdk_major("IMPLEMENTOR=\"JetBrains s.r.o.\"\nJAVA_VERSION=\"21.0.6\"\n"), Some(21));
        assert_eq!(jdk_major("JAVA_VERSION=\"17\"\n"), Some(17));
        assert_eq!(jdk_major("JAVA_VERSION=\"1.8.0_392\"\n"), Some(8));
        assert_eq!(jdk_major("JAVA_VERSION=\"25-ea\"\n"), Some(25));
        assert_eq!(jdk_major("OS_NAME=\"Darwin\"\n"), None);
    }

    #[test]
    fn the_newest_usable_build_tools_are_chosen() {
        let names = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>().into_iter();
        assert_eq!(newest_tools(names(&["34.0.0", "36.0.0", "36.1.0", "37.0.0-rc1", ".DS_Store"])), Some("36.1.0".into()));
        assert_eq!(newest_tools(names(&["36.9.0", "36.10.0"])), Some("36.10.0".into()));
        assert_eq!(newest_tools(names(&["35.0.1"])), None);
    }

    #[test]
    fn only_ready_devices_are_used() {
        let listed = "List of devices attached\nemulator-5554\tdevice\nR58M\tunauthorized\n1A2B3C\tdevice\nemulator-5556\toffline\n\n";
        assert_eq!(connected(listed), ["emulator-5554", "1A2B3C"]);
        assert!(connected("List of devices attached\n\n").is_empty());
    }
    #[test]
    fn web_runtime_follows_the_installed_screens() {
        let mut project = Project::sample("android-web", Mode::Run);
        project.crate_dir = project.dir.join("source");
        write(&project.crate_dir.join("web/panel.html"), b"<p>Panel</p>").unwrap();
        project.screens = r#"{"screens":[{"document":{"tree":[{"widget":"WebView","attrs":{"policy":{"lit":"local"},"asset":{"lit":"panel.html"}}}]}}]}"#.into();
        for enabled in [true, false] {
            generate(&project, "http://127.0.0.1:3040", Path::new("/sdk")).unwrap();
            let files = project.written();
            assert_eq!(files.iter().any(|(path, _)| path.ends_with("WebWidget.kt")), enabled);
            assert_eq!(project.dir.join("android/app/src/main/assets/web/panel.html").exists(), enabled);
            let settings = std::fs::read_to_string(project.dir.join("android/app/build.gradle.kts")).unwrap();
            assert_eq!(settings.contains("androidx.webkit:"), enabled);
            project.screens = r#"{"screens":[]}"#.into();
        }
        std::fs::remove_dir_all(project.dir).unwrap();
    }

}

#[test]
fn verified_links_and_push_are_opt_in() {
    let mut project = super::delivery::sample("android-delivery");
    project.crate_dir = project.dir.join("source");
    let sdk = Path::new("/opt/sdk");
    let config = project.crate_dir.join("android/google-services.json");
    write(&config, br#"{"client":[]}"#).unwrap();
    assert!(generate(&project, "https://example.com", sdk).unwrap_err().contains("no Android client"));
    write(&config, br#"{
        "project_info":{"project_number":"123","project_id":"example"},
        "client":[{"client_info":{"android_client_info":{"package_name":"com.example.todos"},"mobilesdk_app_id":"1:123:android:fake"},
                   "api_key":[{"current_key":"public-id"}]}],
        "other":"never-bundle"
    }"#).unwrap();
    let root = generate(&project, "https://example.com", sdk).unwrap().join("app");
    let text = |name: &str| std::fs::read_to_string(root.join(name)).unwrap();
    let xml = text("src/main/AndroidManifest.xml");
    assert_eq!(xml.matches("autoVerify").count(), 2);
    assert!(xml.contains(r#"android:host="auth.example.com" android:path="/callback""#));
    assert!(xml.contains(r#"android:host="example.com" />"#));
    assert!(xml.contains("POST_NOTIFICATIONS") && xml.contains("PerkMessagingService"));
    let values = text("src/main/res/values/perk_messaging.xml");
    assert!(values.contains("google_app_id") && !values.contains("never-bundle"));
    let push = root.join("src/main/kotlin/dev/perk/ui/Push.kt");
    assert!(push.exists() && text("build.gradle.kts").contains("firebase-messaging"));
    project.config.native = Default::default();
    generate(&project, "https://example.com", sdk).unwrap();
    let xml = text("src/main/AndroidManifest.xml");
    assert!(!xml.contains("autoVerify") && !xml.contains("POST_NOTIFICATIONS"));
    assert!(!root.join("src/main/res/values/perk_messaging.xml").exists());
    assert!(!push.exists() && !text("build.gradle.kts").contains("firebase-messaging"));
    assert!(!text("src/main/kotlin/dev/perk/ui/PerkApp.kt").contains("InstallPush(app)"));
    std::fs::remove_dir_all(project.dir).unwrap();
}
