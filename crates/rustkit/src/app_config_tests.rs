//! `App::configure` against builder calls.

use super::*;
use crate::Config;

fn app() -> App<()> {
    fn no_sources<'a>(_: &'a str, _: &'a RequestContext<()>, _: &'a [(&'a str, &'a str)]) -> Option<BoxFut<'a, Result<serde_json::Value, Error>>> {
        None
    }
    App::new(Manifest { routes: Vec::new(), assets: Vec::new(), client_sources: &[], source_api: no_sources }, ())
}

fn config(text: &str) -> Config {
    Config::parse(text, "rustkit.toml").unwrap()
}

#[test]
fn defaults_without_a_file() {
    let a = app().configure(&Config::default());
    assert!(a.secure_cookies);
    assert_eq!(a.login_path, "/login");
}

#[test]
fn the_file_sets_runtime_keys() {
    let a = app().configure(&config("[server]\nsecure_cookies = false\nlogin_path = \"/sign-in\"\n"));
    assert!(!a.secure_cookies);
    assert_eq!(a.login_path, "/sign-in");
}

#[test]
fn builder_calls_win_before_or_after() {
    let c = config("[server]\nsecure_cookies = false\nlogin_path = \"/sign-in\"\n");
    let before = app().secure_cookies(true).login_path("/in").configure(&c);
    assert!(before.secure_cookies);
    assert_eq!(before.login_path, "/in");
    let after = app().configure(&c).secure_cookies(true).login_path("/in");
    assert!(after.secure_cookies);
    assert_eq!(after.login_path, "/in");
}

#[test]
fn a_file_store_keeps_sessions_across_apps() {
    let path = std::env::temp_dir().join(format!("rk-config-sessions-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let c = config(&format!("[sessions]\nstore = \"file\"\npath = {:?}\n", path.display().to_string()));
    let (id, _) = app().configure(&c).sessions.create(Some("ada".into()));
    let again = app().configure(&c);
    assert_eq!(again.sessions.load(&id).and_then(|s| s.user_id).as_deref(), Some("ada"));
    // A builder store wins over the file.
    let code = app().session_store(SessionStore::default()).configure(&c);
    assert!(code.sessions.load(&id).is_none());
    let _ = std::fs::remove_file(&path);
}
