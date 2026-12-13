//! `perk.toml`: the one configuration file of a Perk app.
//!
//! The compiler reads `[build]` at build time, the runtime reads `[server]`
//! and `[sessions]` at start-up, and the `perk` command reads all of it.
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
//!
//! [sessions]
//! store = "memory"                # or "file"
//! path = "sessions.json"          # the file for store = "file"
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
pub const RUNTIME_SECTIONS: &[&str] = &["server", "sessions"];

/// Everything in `perk.toml`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Config {
    pub build: BuildConfig,
    pub server: ServerConfig,
    pub sessions: SessionsConfig,
}

/// `[build]`: read by the compiler from `build.rs`, and by `perk`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct BuildConfig {
    /// Scope `<style>` blocks to the file that wrote them. Default: on.
    pub css_scope: bool,
    /// Generate an app-wide Tailwind stylesheet. Default: off.
    /// `Build::new().tailwind()` in `build.rs` turns it on as well.
    pub tailwind: bool,
    /// Tailwind's input stylesheet, relative to the crate root. Default:
    /// `src/tailwind.css` if it exists, and otherwise all of Tailwind.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tailwind_input: Option<PathBuf>,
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
        Self { css_scope: true, tailwind: false, tailwind_input: None, dist: "dist".into(), output: Output::Server, base: None }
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
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self { addr: "127.0.0.1:3000".into(), secure_cookies: None, login_path: "/login".into() }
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
    /// `Domain` attribute, such as `.fictionite.com` or `.lvh.me`.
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
            return config.check_base(text, origin);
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
            .and_then(|config| config.check_base(text, origin))
    }

    /// `[build] base` is either absent, `""`, or a prefix such as `/docs`.
    fn check_base(self, text: &str, origin: &str) -> Result<Config, ConfigError> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Config, ConfigError> {
        Config::parse(text, "perk.toml")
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
        assert_eq!(c.sessions.store, StoreKind::File);
        assert_eq!(c.sessions.path, PathBuf::from("/var/lib/app/sessions.json"));
    }

    #[test]
    fn unset_keys_keep_their_defaults() {
        let c = parse("[server]\nlogin_path = \"/in\"\n").unwrap();
        assert_eq!(c.server.addr, "127.0.0.1:3000");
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
        assert!(e.message.contains("addr"), "lists the known keys: {e}");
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
    }

    #[test]
    fn build_keys_are_not_overridden() {
        let mut c = Config::default();
        c.apply_env(env(&[("PERK_BUILD_CSS_SCOPE", "false")])).unwrap();
        assert!(c.build.css_scope);
    }
}
