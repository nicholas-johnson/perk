//! `App::configure` against builder calls.

use super::*;
use crate::Config;

fn app() -> App<()> {
    App::new(Manifest { endpoints: vec![], routes: Vec::new(), assets: Vec::new(), public: Vec::new(), screens: Vec::new(), native_data: Vec::new(), not_found: None, error_page: None, native_not_found: None, static_output: false }, ())
}

fn config(text: &str) -> Config {
    Config::parse(text, "perk.toml").unwrap()
}

#[test]
fn defaults_without_a_file() {
    let a = app().configure(&Config::default());
    assert!(a.secure_cookies);
    assert_eq!(a.login_path, "/login");
    assert_eq!(a.upload_limit, default_upload_limit());
}

#[test]
fn the_file_sets_runtime_keys() {
    let a = app().configure(&config("[server]\nsecure_cookies = false\nlogin_path = \"/sign-in\"\nupload_limit = 33554432\n"));
    assert!(!a.secure_cookies);
    assert_eq!(a.login_path, "/sign-in");
    assert_eq!(a.upload_limit, 33_554_432);
}

#[test]
fn builder_calls_win_before_or_after() {
    let c = config("[server]\nsecure_cookies = false\nlogin_path = \"/sign-in\"\nupload_limit = 33554432\n");
    let before = app().secure_cookies(true).login_path("/in").upload_limit(1024).configure(&c);
    assert!(before.secure_cookies);
    assert_eq!(before.login_path, "/in");
    assert_eq!(before.upload_limit, 1024);
    let after = app().configure(&c).secure_cookies(true).login_path("/in").upload_limit(1024);
    assert!(after.secure_cookies);
    assert_eq!(after.login_path, "/in");
    assert_eq!(after.upload_limit, 1024);
}

#[test]
fn a_file_store_keeps_sessions_across_apps() {
    let path = std::env::temp_dir().join(format!("perk-config-sessions-{}.json", std::process::id()));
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
