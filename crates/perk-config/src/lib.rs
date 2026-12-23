//! `perk.toml`: the one configuration file of a Perk app.
//!
//! The compiler reads `[build]` at build time, the runtime reads `[server]`
//! and `[sessions]` at start-up, `perk native` reads `[native]`, and the
//! `perk` command reads all of it.
//! Every key is optional, and a missing file means the defaults:
//!
//! ```toml
//! [build]
//! css_scope = true                # scope <style> blocks to their file
//! tailwind = false                # app-wide Tailwind stylesheet
//! tailwind_input = "src/tailwind.css"
//! dist = "dist"                   # where `perk build` writes
//! output = "server"               # or "static": every page prerendered
//! # base = "/docs"                # prefix static URLs; "" makes them relative
//!
//! [server]
//! addr = "127.0.0.1:3000"
//! secure_cookies = true           # unset: the app decides (on by default)
//! login_path = "/login"
//! # upload_limit = 33554432       # form body, in bytes; default 8 MiB
//!
//! [sessions]
//! store = "memory"                # or "file"
//! path = "sessions.json"          # the file for store = "file"
//!
//! [native]                        # the phone app `perk native` builds
//! name = "Todos"                  # under the icon
//! id = "com.example.todos"        # the app's id in both stores
//! version = "1.0.0"               # what the stores show
//! build = 1                       # counts up with every upload
//! server = "https://example.com"  # where a released app finds this server
//! icon = "icon.png"               # a 1024 by 1024 PNG
//! accent = "#3366ff"
//! min_version = "1.0.0"           # the server turns older apps away
//! apple_team = "ABCDE12345"       # signs the iOS app
//! android_keystore = "upload.jks" # signs the Android app
//! android_key_alias = "upload"
//! ```
//!
//! Runtime keys can be overridden with environment variables named
//! `PERK_<SECTION>_<KEY>`, such as `PERK_SERVER_ADDR`; see
//! [`Config::apply_env`].
//!
//! Adding a section: give [`Config`] a field with its struct (deriving
//! `Serialize`, `Deserialize` and `Default`, with
//! `#[serde(deny_unknown_fields, default)]`), and list it in
//! [`RUNTIME_SECTIONS`] if the environment may override it.

mod delivery;
pub use delivery::NativeTab;
pub mod routing;

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The file name, looked for in the crate root.
pub const FILE_NAME: &str = "perk.toml";

/// Names a `perk.toml` the running app reads instead of the one it was
/// built with.
pub const CONFIG_ENV: &str = "PERK_CONFIG";

/// Sections whose keys the environment can override, as
/// `PERK_<SECTION>_<KEY>`. Section names must not contain `_`.
pub const RUNTIME_SECTIONS: &[&str] = &["server", "sessions", "native"];

/// Everything in `perk.toml`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Config {
    pub build: BuildConfig,
    pub server: ServerConfig,
    pub sessions: SessionsConfig,
    pub native: NativeConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub test: Option<TestConfig>,
}

/// Browser runner settings. Omitted values use Playwright and Perk defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct TestConfig {
    pub browser: Option<String>,
    pub headless: Option<bool>,
    pub timeout: Option<u64>,
    pub screenshot: Option<String>,
    pub trace: Option<String>,
    pub coverage: TestCoverage,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TestCoverage {
    pub enabled: bool,
    #[serde(flatten)]
    pub thresholds: std::collections::BTreeMap<String, u8>,
}

/// `[build]`: read by the compiler from `build.rs`, and by `perk`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct BuildConfig {
    /// Precache only compiled, versioned public assets. Default off.
    pub service_worker: bool,
    /// Scope `<style>` blocks to the file that wrote them. Default: on.
    pub css_scope: bool,
    /// Generate an app-wide Tailwind stylesheet. Default: off.
    /// `Build::new().tailwind()` in `build.rs` turns it on as well.
    pub tailwind: bool,
    /// Tailwind's input stylesheet, relative to the crate root. Default:
    /// `src/tailwind.css` if it exists, and otherwise all of Tailwind.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tailwind_input: Option<PathBuf>,
    /// Argument vector for bundling literal useModule entries into ESM on stdout.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module_command: Option<Vec<String>>,
    /// Additional crate-relative inputs for asset tools, such as plugin configuration.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub asset_inputs: Vec<PathBuf>,
    /// Where `perk build` writes the prerendered site. Default: `dist`.
    pub dist: PathBuf,
    /// What the app builds to. Default: a server.
    pub output: Output,
    /// URL prefix for the files `App::build` writes. Absent: root paths
    /// (`/guide`), which `perk serve` also uses. `"/docs"` prefixes those
    /// URLs. `""` writes relative URLs, so one `dist/` works at `/` and
    /// in a subdirectory.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
}

impl Default for BuildConfig {
    fn default() -> Self {
        Self { service_worker: false, css_scope: true, tailwind: false, tailwind_input: None, module_command: None, asset_inputs: vec![], dist: "dist".into(), output: Output::Server, base: None }
    }
}

/// `[build] output`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Output {
    /// A server: pages render per request unless they set `prerender`.
    Server,
    /// Files for a static host: every page is prerendered, and anything
    /// that needs a server is an error.
    Static,
}

/// Default `[server] upload_limit`: 8 MiB, for the whole form body.
pub const DEFAULT_UPLOAD_LIMIT: u64 = 8 * 1024 * 1024;

/// `[server]`: read by the app at start-up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ServerConfig {
    /// Where `serve` and `perk dev` listen. Default: `127.0.0.1:3000`.
    pub addr: String,
    /// Whether the session cookie carries `Secure`. Unset, the app decides:
    /// `App` defaults to on, and the app template turns it off on loopback.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secure_cookies: Option<bool>,
    /// Where a page that needs a signed-in user redirects. Default: `/login`.
    pub login_path: String,
    /// Maximum form body, text and files together, in bytes.
    /// Default: [`DEFAULT_UPLOAD_LIMIT`] (8 MiB). A `command` body stays at 1 MiB.
    pub upload_limit: u64,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self { addr: "127.0.0.1:3000".into(), secure_cookies: None, login_path: "/login".into(), upload_limit: DEFAULT_UPLOAD_LIMIT }
    }
}

/// `[sessions]`: read by the app at start-up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SessionsConfig {
    /// Where sessions live. Default: memory.
    pub store: StoreKind,
    /// The file for `store = "file"`, relative to the working directory.
    /// Default: `sessions.json`.
    pub path: PathBuf,
    /// The server for `store = "redis"`, such as `redis://127.0.0.1/`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Signs a visitor out after this many idle minutes. Default: the
    /// store's own (12 hours).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idle_minutes: Option<u64>,
    /// Session cookie name. Default: `perk_session`.
    #[serde(default = "default_cookie_name")]
    pub cookie: String,
    /// `Domain` attribute, such as `.example.com` or `.lvh.me`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    /// `Max-Age` in minutes. Absent: the cookie lasts for the browser session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_age_minutes: Option<u64>,
    /// Further cookies, each with its own session. The first cookie above
    /// stays the one `login` sets.
    #[serde(default)]
    pub cookies: Vec<ExtraCookie>,
}

fn default_cookie_name() -> String {
    "perk_session".into()
}

/// One extra session cookie, named under `[[sessions.cookies]]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ExtraCookie {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_age_minutes: Option<u64>,
}

impl Default for ExtraCookie {
    fn default() -> Self {
        Self { name: String::new(), domain: None, max_age_minutes: None }
    }
}

impl Default for SessionsConfig {
    fn default() -> Self {
        Self {
            store: StoreKind::Memory,
            path: "sessions.json".into(),
            url: None,
            idle_minutes: None,
            cookie: "perk_session".into(),
            domain: None,
            max_age_minutes: None,
            cookies: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StoreKind {
    /// Lost when the process exits.
    Memory,
    /// Saved to `[sessions] path`, so a restart keeps everyone signed in.
    File,
    /// Kept in Redis at `[sessions] url`, so several processes share them.
    /// Needs the `perk` crate's `redis` feature.
    Redis,
}

/// Window thresholds in whole points (iOS) or dp (Android).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct NativeBreakpoints {
    pub medium: u16,
    pub expanded: u16,
}

impl Default for NativeBreakpoints {
    fn default() -> Self {
        Self { medium: 600, expanded: 840 }
    }
}

/// `[native]`: the phone app that `perk native` builds for iOS and Android.
/// The running server reads `min_version` and `name`.
///
/// The passwords of `android_keystore` are not here. `perk native build
/// android` takes them from the environment, so they are never in a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct NativeConfig {
    /// Extra app sources independent of NativeView registrations.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ios_support: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub android_support: Vec<String>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub themes: std::collections::BTreeMap<String, NativeTheme>,
    pub breakpoints: NativeBreakpoints,
    /// The name under the app's icon. Default: the crate's name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The app's id in both stores, such as `com.example.todos`: the bundle
    /// identifier on iOS and the application id on Android. It cannot
    /// change once the app is published.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The version the stores show, and the one the app sends as
    /// `Perk-App-Version`. One to three numbers. Default: `1.0.0`.
    pub version: String,
    /// Counts up with every upload to a store. Default: 1.
    pub build: u64,
    /// Where a released app finds this server: `https://example.com`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// The app's icon: a 1024 by 1024 PNG, relative to the crate root.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<PathBuf>,
    /// The colour of buttons and links, as `#rrggbb`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    /// The oldest app version the server still answers. An older app gets
    /// `426` and shows "update required".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_version: Option<String>,
    /// The Apple developer team that signs the iOS app, such as `ABCDE12345`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apple_team: Option<String>,
    /// The keystore that signs the Android app, relative to the crate root.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub android_keystore: Option<PathBuf>,
    /// The key in `android_keystore`. Default: `upload`.
    pub android_key_alias: String,
    /// Independent native navigation stacks, in display order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<NativeTab>,
    /// Exact HTTPS hosts verified by both operating systems.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub link_hosts: Vec<String>,
    /// Dedicated HTTPS callback, never a content link.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_callback: Option<String>,
    /// Local path opened in a system authentication session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_start: Option<String>,
    /// Local action exchanging an authentication code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_finish: Option<String>,
    /// Local action receiving optional push registration events.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub push_action: Option<String>,
    /// Send an app-generated, server-scoped installation UUID on native requests.
    pub installation_id: bool,
}

impl Default for NativeConfig {
    fn default() -> Self {
        Self {
            ios_support: Vec::new(),
            android_support: Vec::new(),
            themes: Default::default(),
            breakpoints: NativeBreakpoints::default(),
            name: None,
            id: None,
            version: "1.0.0".into(),
            build: 1,
            server: None,
            icon: None,
            accent: None,
            min_version: None,
            apple_team: None,
            android_keystore: None,
            android_key_alias: "upload".into(),
            tabs: Vec::new(),
            link_hosts: Vec::new(),
            auth_callback: None,
            auth_start: None,
            auth_finish: None,
            push_action: None,
            installation_id: false,
        }
    }
}

impl NativeConfig {
    /// What is wrong with a key, as `(key, message)`.
    fn problem(&self) -> Option<(&'static str, String)> {
        if self.breakpoints.medium == 0 {
            return Some(("medium", "[native.breakpoints] medium must be positive".into()));
        }
        if self.breakpoints.expanded <= self.breakpoints.medium {
            return Some(("expanded", "[native.breakpoints] expanded must be greater than medium".into()));
        }
        if let Some(name) = &self.name
            && (name.trim().is_empty() || name.chars().any(char::is_control))
        {
            return Some(("name", "`name` is the text under the app's icon, such as \"Todos\"".into()));
        }
        if let Some(id) = &self.id
            && !valid_app_id(id)
        {
            return Some((
                "id",
                "`id` is written like \"com.example.todos\": two or more parts joined by dots, each starting with a letter, with letters and digits only".into(),
            ));
        }
        if parse_version(&self.version).is_none() {
            return Some(("version", "`version` is one to three numbers joined by dots, such as \"1.2.0\"".into()));
        }
        if self.build == 0 {
            return Some(("build", "`build` starts at 1 and counts up with every upload".into()));
        }
        if let Some(server) = &self.server
            && !valid_server(server)
        {
            return Some(("server", "`server` is where the app finds this server, such as \"https://example.com\". It has no path".into()));
        }
        if let Some(accent) = &self.accent
            && parse_color(accent).is_none()
        {
            return Some(("accent", "`accent` is a colour written as \"#rrggbb\", such as \"#3366ff\"".into()));
        }
        if let Some(min) = &self.min_version
            && parse_version(min).is_none()
        {
            return Some(("min_version", "`min_version` is one to three numbers joined by dots, such as \"1.2.0\"".into()));
        }
        if let Some(team) = &self.apple_team
            && !(team.len() == 10 && team.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()))
        {
            return Some(("apple_team", "`apple_team` is the ten letters and digits of your Apple developer team, such as \"ABCDE12345\"".into()));
        }
        if self.android_key_alias.trim().is_empty() {
            return Some(("android_key_alias", "`android_key_alias` names the key in the keystore, such as \"upload\"".into()));
        }
        for (name, theme) in &self.themes {
            if let Some(message) = theme.problem(name) {
                return Some(("themes", message));
            }
        }
        delivery::problem(self)
    }
}

/// `1.2.0` as `[1, 2, 0]`: one to three numbers joined by dots. A part that
/// is left out is 0, so `1.2` is `[1, 2, 0]`.
pub fn parse_version(text: &str) -> Option<[u64; 3]> {
    let mut out = [0u64; 3];
    for (i, part) in text.split('.').enumerate() {
        if i == 3 || part.is_empty() || part.len() > 9 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        out[i] = part.parse().ok()?;
    }
    Some(out)
}

/// `#rrggbb` or `#rgb` as red, green and blue.
pub fn parse_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let digit = |i: usize| u8::from_str_radix(&hex[i..=i], 16).ok();
    match hex.len() {
        3 => Some([digit(0)? * 17, digit(1)? * 17, digit(2)? * 17]),
        6 => Some([digit(0)? * 16 + digit(1)?, digit(2)? * 16 + digit(3)?, digit(4)? * 16 + digit(5)?]),
        _ => None,
    }
}

/// An id both stores accept. iOS allows a hyphen and Android an underscore,
/// and neither allows the other's, so an id here has neither.
fn valid_app_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('.').collect();
    parts.len() >= 2 && parts.iter().all(|p| p.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// `https://example.com` or `http://localhost:3000`: a scheme, a host and
/// perhaps a port. Whether `http` is allowed is decided when the app is built.
fn valid_server(server: &str) -> bool {
    let Some(host) = server.strip_prefix("https://").or_else(|| server.strip_prefix("http://")) else {
        return false;
    };
    let host = host.strip_suffix('/').unwrap_or(host);
    !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']'))
}

/// A bad `perk.toml` or environment override. Displays as
/// `error: <where>: <what>`.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigError {
    /// The file (with line and column when known) or environment variable.
    pub origin: String,
    pub message: String,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "error: {}: {}", self.origin, self.message)
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    /// Parses `perk.toml` text. `origin` names it in errors.
    pub fn parse(text: &str, origin: &str) -> Result<Config, ConfigError> {
        let mut table: toml::Table = text.parse().map_err(|e: toml::de::Error| from_toml(&e, text, origin))?;
        // A top-level `css_scope` still works; it means `[build] css_scope`.
        // Without the legacy key, deserialize the text itself so errors
        // carry line and column.
        if !table.contains_key("css_scope") {
            let config: Config = toml::from_str(text).map_err(|e: toml::de::Error| from_toml(&e, text, origin))?;
            return config.check(text, origin);
        }
        if let Some(v) = table.remove("css_scope") {
            let build = table.entry("build").or_insert_with(|| toml::Value::Table(toml::Table::new()));
            let Some(build) = build.as_table_mut() else {
                return Err(ConfigError { origin: origin.into(), message: "`build` must be a table".into() });
            };
            if build.contains_key("css_scope") {
                return Err(ConfigError {
                    origin: origin.into(),
                    message: "`css_scope` is set twice; keep the one under `[build]` and remove the top-level one".into(),
                });
            }
            build.insert("css_scope".into(), v);
        }
        Config::deserialize(toml::Value::Table(table))
            .map_err(|e| {
                // Values from a table carry no spans; find the key in the text.
                let message = describe(&e);
                let line = e.message().split('`').nth(1).and_then(|key| line_of_key(text, key));
                ConfigError { origin: line.map_or_else(|| origin.to_owned(), |l| format!("{origin}:{l}")), message }
            })
            .and_then(|config| config.check(text, origin))
    }

    /// Checks the values serde cannot: `[build] base` is either absent,
    /// `""`, or a prefix such as `/docs`, and `[native]` holds what the
    /// stores accept.
    fn check(self, text: &str, origin: &str) -> Result<Config, ConfigError> {
        if let Some((key, message)) = self.native.problem() {
            let at = line_of_key(text, key).map_or_else(|| origin.to_owned(), |l| format!("{origin}:{l}"));
            return Err(ConfigError { origin: at, message });
        }
        if let Some(args) = &self.build.module_command
            && (args.first().is_none_or(|s| s.trim().is_empty() || s == "{entry}") || !args[1..].iter().any(|s| s == "{entry}"))
        {
            let at = line_of_key(text, "module_command").map_or_else(|| origin.to_owned(), |l| format!("{origin}:{l}"));
            return Err(ConfigError { origin: at, message: "`module_command` needs an executable and a `{entry}` argument".into() });
        }
        if let Some(base) = &self.build.base
            && !valid_base(base)
        {
            let at = line_of_key(text, "base").map_or_else(|| origin.to_owned(), |l| format!("{origin}:{l}"));
            return Err(ConfigError {
                origin: at,
                message: "`base` is \"\" for relative URLs, or a prefix like \"/docs\" (a leading slash, no trailing slash)".into(),
            });
        }
        Ok(self)
    }

    /// Reads a `perk.toml`. A missing file gives the defaults.
    pub fn read(path: &Path) -> Result<Config, ConfigError> {
        let origin = path.display().to_string();
        match std::fs::read_to_string(path) {
            Ok(text) => Config::parse(&text, &origin),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(ConfigError { origin, message: format!("can't read it: {e}") }),
        }
    }

    /// Reads `perk.toml` from a crate directory.
    pub fn load(dir: &Path) -> Result<Config, ConfigError> {
        Config::read(&dir.join(FILE_NAME))
    }

    /// What a running app uses: the file named by `$PERK_CONFIG` if set,
    /// and otherwise `embedded` (the app's own file, built into it), with
    /// the environment's overrides applied.
    pub fn runtime(embedded: &str, origin: &str) -> Result<Config, ConfigError> {
        let config = match std::env::var_os(CONFIG_ENV).filter(|p| !p.is_empty()) {
            Some(path) => {
                let path = PathBuf::from(path);
                if !path.is_file() {
                    return Err(ConfigError { origin: format!("${CONFIG_ENV}"), message: format!("{} is not a file", path.display()) });
                }
                Config::read(&path)?
            }
            None => Config::parse(embedded, origin)?,
        };
        config.with_env()
    }

    /// [`Config::apply_env`] with the process environment.
    pub fn with_env(mut self) -> Result<Config, ConfigError> {
        self.apply_env(std::env::vars())?;
        Ok(self)
    }

    /// Overrides runtime keys from `PERK_<SECTION>_<KEY>` variables, for
    /// sections in [`RUNTIME_SECTIONS`]: `PERK_SERVER_ADDR=0.0.0.0:8080`,
    /// `PERK_SERVER_SECURE_COOKIES=false`, `PERK_SESSIONS_STORE=file`.
    /// Booleans accept `true`/`false`/`1`/`0`. Other variables are ignored;
    /// an unknown key in a runtime section is an error.
    pub fn apply_env(&mut self, vars: impl IntoIterator<Item = (String, String)>) -> Result<(), ConfigError> {
        let mut vars: Vec<(String, String)> = vars.into_iter().filter(|(k, _)| env_target(k).is_some()).collect();
        vars.sort();
        for (name, raw) in vars {
            let (section, key) = env_target(&name).expect("filtered above");
            let err = |message: String| ConfigError { origin: format!("environment variable {name}"), message };
            let mut table = toml::Table::try_from(&*self).map_err(|e| err(e.to_string()))?;
            let sect = table.entry(section).or_insert_with(|| toml::Value::Table(toml::Table::new()));
            let sect = sect.as_table_mut().ok_or_else(|| err(format!("`{section}` is not a table")))?;
            let candidates = match sect.get(&key) {
                Some(toml::Value::Boolean(_)) => vec![toml::Value::Boolean(parse_bool(&raw).ok_or_else(|| err(format!("expected true or false, got `{raw}`")))?)],
                Some(toml::Value::Integer(_)) => vec![toml::Value::Integer(raw.trim().parse().map_err(|_| err(format!("expected a whole number, got `{raw}`")))?)],
                Some(_) => vec![toml::Value::String(raw.clone())],
                // An unset optional key has no type to go by: try a boolean,
                // then a whole number, then text, and keep the first that fits.
                None => {
                    let mut v = Vec::new();
                    if let Some(b) = parse_bool(&raw) {
                        v.push(toml::Value::Boolean(b));
                    }
                    if let Ok(n) = raw.trim().parse::<i64>() {
                        v.push(toml::Value::Integer(n));
                    }
                    v.push(toml::Value::String(raw.clone()));
                    v
                }
            };
            let mut last = None;
            for value in candidates {
                let mut t = table.clone();
                if let Some(toml::Value::Table(sect)) = t.get_mut(section) {
                    sect.insert(key.clone(), value);
                }
                match Config::deserialize(toml::Value::Table(t)) {
                    Ok(c) => {
                        *self = c;
                        last = None;
                        break;
                    }
                    Err(e) => last = Some(e),
                }
            }
            if let Some(e) = last {
                return Err(err(describe(&e)));
            }
            if let Some((_, message)) = self.native.problem() {
                return Err(err(message));
            }
        }
        Ok(())
    }
}

/// `PERK_SERVER_SECURE_COOKIES` → `("server", "secure_cookies")`.
fn env_target(name: &str) -> Option<(&'static str, String)> {
    let rest = name.strip_prefix("PERK_")?;
    RUNTIME_SECTIONS.iter().find_map(|s| {
        let key = rest.strip_prefix(&s.to_ascii_uppercase())?.strip_prefix('_')?;
        (!key.is_empty()).then(|| (*s, key.to_ascii_lowercase()))
    })
}

/// `""` or `/docs` (one or more segments). `/` alone would make `//guide`.
fn valid_base(base: &str) -> bool {
    if base.is_empty() {
        return true;
    }
    let ok = base.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~'));
    ok && base.starts_with('/') && !base.contains("//") && !base.ends_with('/')
}

fn parse_bool(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

/// Serde's message, with "field" said the way a TOML file says it.
fn describe(e: &toml::de::Error) -> String {
    e.message().trim_end().replace("unknown field", "unknown key").replace("missing field", "missing key")
}

fn from_toml(e: &toml::de::Error, text: &str, origin: &str) -> ConfigError {
    let mut message = describe(e);
    let origin = match e.span() {
        Some(span) => {
            let before = &text[..span.start.min(text.len())];
            let line = before.matches('\n').count() + 1;
            let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
            // Name the section an unknown key sits in.
            if let Some(key) = message.strip_prefix("unknown key `").and_then(|r| r.split('`').next()).map(str::to_owned) {
                let above = before.rsplit_once('\n').map_or("", |(a, _)| a);
                match above.lines().rev().map(str::trim).find(|l| l.starts_with('[')) {
                    Some(header) => {
                        let header = header.split('#').next().unwrap_or(header).trim();
                        message = message.replacen("`, ", &format!("` in {header}, "), 1);
                    }
                    // A section's key written at the top: say where it goes.
                    None => {
                        let defaults = toml::Table::try_from(Config::default()).unwrap_or_default();
                        let mut homes = defaults.iter().filter(|(_, v)| v.as_table().is_some_and(|t| t.contains_key(&key))).map(|(s, _)| format!("[{s}]"));
                        if let Some(home) = homes.next() {
                            message = format!("`{key}` belongs under {home}");
                        }
                    }
                }
            }
            format!("{origin}:{line}:{col}")
        }
        None => origin.to_owned(),
    };
    ConfigError { origin, message }
}

/// The line where `key` is set (`key = ...`) or opened (`[key]`).
fn line_of_key(text: &str, key: &str) -> Option<usize> {
    text.lines().position(|l| {
        let l = l.trim_start();
        l.strip_prefix(key).is_some_and(|r| r.trim_start().starts_with('=')) || l.trim_end() == format!("[{key}]")
    })
    .map(|i| i + 1)
}

/// Optional overrides for the platform's semantic colours and text roles.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NativeTheme {
    pub light: std::collections::BTreeMap<String, String>,
    pub dark: std::collections::BTreeMap<String, String>,
    pub fonts: std::collections::BTreeMap<String, String>,
    pub sizes: std::collections::BTreeMap<String, u16>,
}

impl NativeTheme {
    fn problem(&self, name: &str) -> Option<String> {
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            return Some(format!("invalid native theme name {name:?}"));
        }
        for (key, value) in self.light.iter().chain(&self.dark) {
            if !matches!(key.as_str(), "primary" | "secondary" | "accent" | "danger" | "success" | "inverse" | "surface" | "raised")
                || parse_color(value).is_none() {
                return Some(format!("invalid colour {key} in native theme {name}"));
            }
        }
        for key in self.fonts.keys().chain(self.sizes.keys()) {
            if !matches!(key.as_str(), "title" | "heading" | "body" | "caption")
                || self.fonts.get(key).is_some_and(|font| !matches!(font.as_str(), "system" | "serif" | "sans" | "monospace"))
                || self.sizes.get(key).is_some_and(|n| !(1..=256).contains(n)) {
                return Some(format!("invalid font or size for {key} in native theme {name}"));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Config, ConfigError> {
        Config::parse(text, "perk.toml")
    }

    #[test]
    fn native_themes_validate_semantic_roles_and_scalable_sizes() {
        let config = parse("[native.themes.paper]\nlight.primary = '#332211'\ndark.accent = '#fed'\nfonts.heading = 'serif'\nsizes.body = 18").unwrap();
        assert_eq!(config.native.themes["paper"].sizes["body"], 18);
        for invalid in ["light.brand = '#333'", "dark.surface = 'red'", "sizes.body = 0",
                        "fonts.heading = 'unknown'", "sizes.title = 257", "sizes.small = 12"] {
            assert!(parse(&format!("[native.themes.paper]\n{invalid}")).is_err(), "{invalid}");
        }
    }

    #[test]
    fn module_command_requires_an_executable_and_entry() {
        for args in ["[]", "['']", "['esbuild']", "['{entry}', '{entry}']"] {
            let error = parse(&format!("[build]\nmodule_command = {args}")).unwrap_err();
            assert!(error.message.contains("module_command"));
        }
        let config = parse("[build]\nmodule_command = ['esbuild', '{entry}']\nasset_inputs = ['tools']").unwrap();
        assert_eq!(config.build.asset_inputs, [PathBuf::from("tools")]);
    }

    #[test]
    fn a_missing_or_empty_file_gives_the_defaults() {
        let d = Config::default();
        assert_eq!(parse("").unwrap(), d);
        assert_eq!(parse("# nothing\n").unwrap(), d);
        assert_eq!(Config::load(Path::new("/nonexistent/perk-config-test")).unwrap(), d);
        assert!(d.build.css_scope);
        assert!(!d.build.tailwind);
        assert_eq!(d.build.dist, PathBuf::from("dist"));
        assert_eq!(d.build.base, None);
        assert_eq!(d.server.addr, "127.0.0.1:3000");
        assert_eq!(d.server.secure_cookies, None);
        assert_eq!(d.server.login_path, "/login");
        assert_eq!(d.server.upload_limit, DEFAULT_UPLOAD_LIMIT);
        assert_eq!(d.sessions.store, StoreKind::Memory);
        assert_eq!(d.sessions.path, PathBuf::from("sessions.json"));
    }

    #[test]
    fn parses_every_section() {
        let c = parse(
            r#"
            [build]
            css_scope = false
            tailwind = true
            tailwind_input = "styles/app.css"
            dist = "public"
            output = "static"
            base = "/docs"

            [server]
            addr = "0.0.0.0:8080"
            secure_cookies = false
            login_path = "/sign-in"

            [sessions]
            store = "file"
            path = "/var/lib/app/sessions.json"
            "#,
        )
        .unwrap();
        assert!(!c.build.css_scope);
        assert!(c.build.tailwind);
        assert_eq!(c.build.tailwind_input.as_deref(), Some(Path::new("styles/app.css")));
        assert_eq!(c.build.dist, PathBuf::from("public"));
        assert_eq!(c.build.output, Output::Static);
        assert_eq!(c.build.base.as_deref(), Some("/docs"));
        assert_eq!(c.server.addr, "0.0.0.0:8080");
        assert_eq!(c.server.secure_cookies, Some(false));
        assert_eq!(c.server.login_path, "/sign-in");
        assert_eq!(c.server.upload_limit, DEFAULT_UPLOAD_LIMIT);
        assert_eq!(c.sessions.store, StoreKind::File);
        assert_eq!(c.sessions.path, PathBuf::from("/var/lib/app/sessions.json"));
    }

    #[test]
    fn unset_keys_keep_their_defaults() {
        let c = parse("[server]\nlogin_path = \"/in\"\nupload_limit = 1024\n").unwrap();
        assert_eq!(c.server.addr, "127.0.0.1:3000");
        assert_eq!(c.server.upload_limit, 1024);
        assert_eq!(c.build, BuildConfig::default());
    }

    #[test]
    fn a_top_level_css_scope_still_works() {
        assert!(!parse("css_scope = false\n").unwrap().build.css_scope);
        assert!(!parse("css_scope = false\n[build]\ntailwind = true\n").unwrap().build.css_scope);
        let e = parse("css_scope = false\n[build]\ncss_scope = true\n").unwrap_err();
        assert!(e.message.contains("[build]"), "{e}");
    }

    #[test]
    fn unknown_keys_are_errors_naming_the_file_and_key() {
        let e = parse("[server]\naddr = \"x\"\nport = 3000\n").unwrap_err();
        assert_eq!(e.origin, "perk.toml:3:1");
        assert!(e.message.contains("unknown key `port` in [server]"), "{e}");
        assert!(e.message.contains("expected one of `addr`, `secure_cookies`, `login_path`, `upload_limit`"), "lists the known keys: {e}");
        assert!(e.to_string().starts_with("error: perk.toml:3:1: "), "{e}");

        let e = parse("[database]\nurl = \"x\"\n").unwrap_err();
        assert_eq!(e.origin, "perk.toml:1:2");
        assert!(e.message.contains("unknown key `database`"), "{e}");

        let e = parse("tailwind = true\n").unwrap_err();
        assert_eq!(e.message, "`tailwind` belongs under [build]");
    }

    #[test]
    fn base_is_a_prefix_or_empty() {
        assert_eq!(parse("[build]\nbase = \"\"\n").unwrap().build.base.as_deref(), Some(""));
        assert_eq!(parse("[build]\nbase = \"/a/b\"\n").unwrap().build.base.as_deref(), Some("/a/b"));
        let e = parse("[build]\nbase = \"docs\"\n").unwrap_err();
        assert!(e.message.contains("prefix"), "{e}");
        assert!(e.origin.contains(':'));
        assert!(parse("[build]\nbase = \"/docs/\"\n").is_err());
        assert!(parse("[build]\nbase = \"/\"\n").is_err());
    }

    #[test]
    fn bad_values_are_errors() {
        let e = parse("[build]\ncss_scope = \"no\"\n").unwrap_err();
        assert!(e.message.contains("bool"), "{e}");
        let e = parse("[sessions]\nstore = \"carrier-pigeon\"\n").unwrap_err();
        assert!(e.message.contains("memory") && e.message.contains("file"), "{e}");
        let e = parse("[server\n").unwrap_err();
        assert_eq!(e.origin, "perk.toml:1:8");
    }

    fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn the_environment_overrides_runtime_keys() {
        let mut c = parse("[server]\naddr = \"127.0.0.1:4000\"\nsecure_cookies = true\n").unwrap();
        c.apply_env(env(&[
            ("PERK_SERVER_ADDR", "0.0.0.0:8080"),
            ("PERK_SERVER_SECURE_COOKIES", "0"),
            ("PERK_SERVER_LOGIN_PATH", "/in"),
            ("PERK_SERVER_UPLOAD_LIMIT", "33554432"),
            ("PERK_SESSIONS_STORE", "file"),
            ("PERK_SESSIONS_PATH", "/data/s.json"),
            // Not config: left alone.
            ("PERK_DEV", "1"),
            ("PERK_TAILWIND", "/bin/tw"),
            ("PATH", "/bin"),
        ]))
        .unwrap();
        assert_eq!(c.server.addr, "0.0.0.0:8080");
        assert_eq!(c.server.secure_cookies, Some(false));
        assert_eq!(c.server.login_path, "/in");
        assert_eq!(c.server.upload_limit, 33_554_432);
        assert_eq!(c.sessions.store, StoreKind::File);
        assert_eq!(c.sessions.path, PathBuf::from("/data/s.json"));
        assert_eq!(c.build, BuildConfig::default());
    }

    #[test]
    fn sessions_can_live_in_redis() {
        let c = parse("[sessions]\nstore = \"redis\"\nurl = \"redis://127.0.0.1/\"\nidle_minutes = 30\n").unwrap();
        assert_eq!(c.sessions.store, StoreKind::Redis);
        assert_eq!(c.sessions.url.as_deref(), Some("redis://127.0.0.1/"));
        assert_eq!(c.sessions.idle_minutes, Some(30));
        let mut c = Config::default();
        c.apply_env(env(&[("PERK_SESSIONS_STORE", "redis"), ("PERK_SESSIONS_URL", "redis://cache/")])).unwrap();
        assert_eq!(c.sessions.store, StoreKind::Redis);
        assert_eq!(c.sessions.url.as_deref(), Some("redis://cache/"));
        c.apply_env(env(&[("PERK_SESSIONS_IDLE_MINUTES", "45")])).unwrap();
        assert_eq!(c.sessions.idle_minutes, Some(45));
    }

    #[test]
    fn an_unset_optional_key_takes_a_boolean() {
        let mut c = Config::default();
        c.apply_env(env(&[("PERK_SERVER_SECURE_COOKIES", "true")])).unwrap();
        assert_eq!(c.server.secure_cookies, Some(true));
    }

    #[test]
    fn bad_environment_overrides_name_the_variable() {
        let e = Config::default().apply_env(env(&[("PERK_SERVER_PORT", "80")])).unwrap_err();
        assert_eq!(e.origin, "environment variable PERK_SERVER_PORT");
        assert!(e.message.contains("unknown key `port`"), "{e}");

        let e = Config::default().apply_env(env(&[("PERK_SESSIONS_STORE", "carrier-pigeon")])).unwrap_err();
        assert_eq!(e.origin, "environment variable PERK_SESSIONS_STORE");

        let mut c = parse("[server]\nsecure_cookies = true\n").unwrap();
        let e = c.apply_env(env(&[("PERK_SERVER_SECURE_COOKIES", "maybe")])).unwrap_err();
        assert!(e.message.contains("true or false"), "{e}");

        let e = Config::default().apply_env(env(&[("PERK_SERVER_UPLOAD_LIMIT", "lots")])).unwrap_err();
        assert_eq!(e.origin, "environment variable PERK_SERVER_UPLOAD_LIMIT");
        assert!(e.message.contains("whole number"), "{e}");
    }

    #[test]
    fn native_breakpoints_are_ordered_and_default_independently() {
        assert_eq!(parse("").unwrap().native.breakpoints, NativeBreakpoints { medium: 600, expanded: 840 });
        for (settings, medium, expanded) in [("medium = 640", 640, 840), ("expanded = 1024", 600, 1024)] {
            let config = parse(&format!("[native.breakpoints]\n{settings}")).unwrap();
            assert_eq!(config.native.breakpoints, NativeBreakpoints { medium, expanded });
        }
        for invalid in ["medium = 0", "medium = 840", "expanded = 599", "medium = -1", "expanded = 900.5", "large = 950"] {
            assert!(parse(&format!("[native.breakpoints]\n{invalid}")).is_err(), "{invalid}");
        }
    }

    #[test]
    fn native_describes_the_phone_app() {
        let d = Config::default().native;
        assert_eq!((d.version.as_str(), d.build, d.android_key_alias.as_str()), ("1.0.0", 1, "upload"));
        assert_eq!((d.name, d.id, d.server, d.min_version), (None, None, None, None));
        let c = parse(
            r##"
            [native]
            name = "Todos"
            id = "com.example.todos"
            version = "1.4"
            build = 12
            server = "https://todos.example.com"
            icon = "art/icon.png"
            accent = "#3366ff"
            min_version = "1.2.0"
            apple_team = "ABCDE12345"
            android_keystore = "keys/upload.jks"
            android_key_alias = "todos"
            "##,
        )
        .unwrap()
        .native;
        assert_eq!(c.name.as_deref(), Some("Todos"));
        assert_eq!(c.id.as_deref(), Some("com.example.todos"));
        assert_eq!((c.version.as_str(), c.build), ("1.4", 12));
        assert_eq!(c.server.as_deref(), Some("https://todos.example.com"));
        assert_eq!(c.icon.as_deref(), Some(Path::new("art/icon.png")));
        assert_eq!(c.accent.as_deref(), Some("#3366ff"));
        assert_eq!(c.min_version.as_deref(), Some("1.2.0"));
        assert_eq!(c.apple_team.as_deref(), Some("ABCDE12345"));
        assert_eq!(c.android_keystore.as_deref(), Some(Path::new("keys/upload.jks")));
        assert_eq!(c.android_key_alias, "todos");
    }

    #[test]
    fn native_values_the_stores_refuse_are_errors() {
        for (text, key, says) in [
            ("id = \"todos\"", "id", "com.example.todos"),
            ("id = \"com.example.my-app\"", "id", "letters and digits"),
            ("id = \"com.1example.app\"", "id", "starting with a letter"),
            ("version = \"1.0.0-beta\"", "version", "numbers"),
            ("version = \"1.2.3.4\"", "version", "one to three"),
            ("build = 0", "build", "starts at 1"),
            ("server = \"example.com\"", "server", "https://example.com"),
            ("server = \"https://example.com/app\"", "server", "no path"),
            ("accent = \"blue\"", "accent", "#rrggbb"),
            ("min_version = \"latest\"", "min_version", "numbers"),
            ("apple_team = \"my team\"", "apple_team", "ten letters and digits"),
            ("name = \"\"", "name", "under the app's icon"),
        ] {
            let e = parse(&format!("[native]\n{text}\n")).unwrap_err();
            assert_eq!(e.origin, "perk.toml:2", "{text}");
            assert!(e.message.contains(&format!("`{key}`")) && e.message.contains(says), "{text}: {e}");
        }
        let e = parse("[native]\nkeystore_password = \"hunter2\"\n").unwrap_err();
        assert!(e.message.contains("unknown key `keystore_password` in [native]"), "{e}");
        // A server on this machine is fine here: only a release build refuses it.
        assert!(parse("[native]\nserver = \"http://localhost:3000\"\n").is_ok());
    }

    #[test]
    fn versions_and_colours_are_read() {
        assert_eq!(parse_version("1.2.3"), Some([1, 2, 3]));
        assert_eq!(parse_version("2"), Some([2, 0, 0]));
        assert_eq!(parse_version("1.10"), Some([1, 10, 0]));
        assert!(parse_version("1.10") > parse_version("1.9.9"));
        for bad in ["", "1.", ".1", "1..2", "1.2.3.4", "v1", "1.2-rc", " 1", "1 "] {
            assert_eq!(parse_version(bad), None, "{bad:?}");
        }
        assert_eq!(parse_color("#3366ff"), Some([0x33, 0x66, 0xff]));
        assert_eq!(parse_color("#FA0"), Some([0xff, 0xaa, 0x00]));
        for bad in ["3366ff", "#3366f", "#gggggg", "#", "blue"] {
            assert_eq!(parse_color(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_environment_raises_the_minimum_version() {
        let mut c = Config::default();
        c.apply_env(env(&[("PERK_NATIVE_MIN_VERSION", "2.1.0")])).unwrap();
        assert_eq!(c.native.min_version.as_deref(), Some("2.1.0"));
        let e = c.apply_env(env(&[("PERK_NATIVE_MIN_VERSION", "soon")])).unwrap_err();
        assert_eq!(e.origin, "environment variable PERK_NATIVE_MIN_VERSION");
        assert!(e.message.contains("`min_version`"), "{e}");
    }

    #[test]
    fn build_keys_are_not_overridden() {
        let mut c = Config::default();
        c.apply_env(env(&[("PERK_BUILD_CSS_SCOPE", "false")])).unwrap();
        assert!(c.build.css_scope);
    }
}
