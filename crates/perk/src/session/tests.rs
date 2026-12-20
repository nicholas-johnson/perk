use super::*;
use std::collections::BTreeMap;

use crate::context::RequestContext;

fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("perk-sessions-{}", random_token()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn persistent_store_survives_a_restart() {
    let dir = temp_dir();
    let path = dir.join("sessions.json");

    let first = SessionStore::persistent(path.clone());
    let (alice, data) = first.create(Some("alice".into()));
    let (gone, _) = first.create(None);
    first.destroy(&gone);

    let second = SessionStore::persistent(&path);
    let loaded = second.load(&alice).expect("session kept");
    assert_eq!(loaded.user_id.as_deref(), Some("alice"));
    assert_eq!(loaded.csrf, data.csrf);
    assert!(second.load(&gone).is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn persistent_store_keeps_the_idle_clock() {
    let dir = temp_dir();
    let path = dir.join("sessions.json");
    let old = u64::try_from(
        SystemTime::now()
            .checked_sub(Duration::from_secs(13 * 60 * 60))
            .unwrap()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    let fresh = u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    let body = serde_json::json!({
        "old": {"user_id": "alice", "csrf": "abc", "last_seen_ms": old},
        "new": {"user_id": null, "csrf": "def", "last_seen_ms": fresh},
    });
    std::fs::write(&path, serde_json::to_vec(&body).unwrap()).unwrap();

    let store = SessionStore::persistent(&path);
    assert!(
        store.load("old").is_none(),
        "idle timeout still applies after a restart"
    );
    assert_eq!(store.load("new").unwrap().csrf, "def");

    let again = SessionStore::persistent(&path);
    assert!(
        again.load("old").is_none(),
        "presenting an expired id removes it from the file"
    );
    assert!(again.load("new").is_some());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn persistent_store_reads_a_legacy_file() {
    let dir = temp_dir();
    let path = dir.join("sessions.json");
    std::fs::write(&path, br#"{"abc":["alice","tok"]}"#).unwrap();

    let store = SessionStore::persistent(&path);
    let loaded = store.load("abc").expect("legacy file");
    assert_eq!(loaded.user_id.as_deref(), Some("alice"));
    assert_eq!(loaded.csrf, "tok");
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn session_file_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_dir();
    let path = dir.join("sessions.json");
    let store = SessionStore::persistent(&path);
    store.create(Some("alice".into()));
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    std::fs::remove_dir_all(dir).unwrap();
}

// ---- The backend contract, run against every backend ----------------------

fn data(user: Option<&str>) -> SessionData {
    SessionData {
        user_id: user.map(str::to_owned),
        csrf: random_token(),
        values: BTreeMap::new(),
    }
}

/// What every [`SessionBackend`] must do. Idle times are short real times,
/// so a backend that enforces expiry on its own (Redis) is held to them too.
async fn backend_contract(b: &dyn SessionBackend) {
    let long = Duration::from_secs(60);

    // put, get
    let (a, a_data) = (random_token(), data(Some("alice")));
    b.put(&a, &a_data, long).await.unwrap();
    assert_eq!(b.get(&a, long).await.unwrap(), Some(a_data.clone()));
    assert_eq!(b.get(&random_token(), long).await.unwrap(), None, "unknown id");

    // put replaces
    let replaced = data(Some("alice"));
    b.put(&a, &replaced, long).await.unwrap();
    assert_eq!(b.get(&a, long).await.unwrap(), Some(replaced.clone()));

    // delete, and deleting again is fine
    b.delete(&a).await.unwrap();
    assert_eq!(b.get(&a, long).await.unwrap(), None);
    b.delete(&a).await.unwrap();

    // rotate drops the old id and stores the new one
    let (anon, anon_data) = (random_token(), data(None));
    b.put(&anon, &anon_data, long).await.unwrap();
    let (signed_in, signed_in_data) = (random_token(), data(Some("bob")));
    b.rotate(Some(&anon), &signed_in, &signed_in_data, long).await.unwrap();
    assert_eq!(b.get(&anon, long).await.unwrap(), None, "old id is dead");
    assert_eq!(b.get(&signed_in, long).await.unwrap(), Some(signed_in_data));
    let fresh = random_token();
    b.rotate(None, &fresh, &data(None), long).await.unwrap();
    assert!(b.get(&fresh, long).await.unwrap().is_some());

    // Each wait must be shorter than the timeout, but together they must
    // exceed it. Leave room for the file backend to sync on busy CI disks.
    let idle = Duration::from_secs(2);
    let interval = Duration::from_millis(1100);
    let (kept, gone) = (random_token(), random_token());
    b.put(&gone, &data(Some("dave")), idle).await.unwrap();
    b.put(&kept, &data(Some("carol")), idle).await.unwrap();
    tokio::time::sleep(interval).await;
    assert!(b.get(&kept, idle).await.unwrap().is_some());
    tokio::time::sleep(interval).await;
    assert!(b.get(&kept, idle).await.unwrap().is_some(), "read renewed the session");
    assert_eq!(b.get(&gone, idle).await.unwrap(), None, "idle session expired");

    for id in [&signed_in, &fresh, &kept] {
        b.delete(id).await.unwrap();
    }
}

#[tokio::test]
async fn memory_backend_keeps_the_contract() {
    backend_contract(&MemoryBackend::new(None)).await;
}

#[tokio::test]
async fn file_backend_keeps_the_contract() {
    let dir = temp_dir();
    backend_contract(&MemoryBackend::new(Some(dir.join("sessions.json")))).await;
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn memory_backend_sweeps_expired_sessions() {
    let b = MemoryBackend::new(None);
    let idle = Duration::from_millis(1);
    let stale = random_token();
    b.rotate_now(None, &stale, &data(None), idle);
    std::thread::sleep(Duration::from_millis(5));
    b.state.lock().unwrap().last_sweep = UNIX_EPOCH;
    b.rotate_now(None, &random_token(), &data(None), idle);
    let state = b.state.lock().unwrap();
    assert!(!state.sessions.contains_key(&stale));
    assert_eq!(state.sessions.len(), 1);
}

// ---- SessionStore over a backend that really waits ------------------------

/// Wraps a backend so every call yields to the runtime first, the way a
/// network backend does. It also panics if it is ever polled outside a Tokio
/// runtime, which proves the store runs it on the session thread.
struct Remote<B>(B);

impl<B: SessionBackend> SessionBackend for Remote<B> {
    fn get<'a>(&'a self, id: &'a str, idle: Duration) -> BoxFut<'a, Result<Option<SessionData>, BackendError>> {
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(1)).await;
            self.0.get(id, idle).await
        })
    }
    fn put<'a>(&'a self, id: &'a str, data: &'a SessionData, idle: Duration) -> BoxFut<'a, Result<(), BackendError>> {
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(1)).await;
            self.0.put(id, data, idle).await
        })
    }
    fn delete<'a>(&'a self, id: &'a str) -> BoxFut<'a, Result<(), BackendError>> {
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(1)).await;
            self.0.delete(id).await
        })
    }
}

#[tokio::test]
async fn remote_style_backend_keeps_the_contract() {
    backend_contract(&Remote(MemoryBackend::new(None))).await;
}

fn store_round_trip(store: &SessionStore) {
    let (id, data) = store.create(Some("alice".into()));
    assert_eq!(id.len(), 64);
    assert_eq!(store.load(&id), Some(data.clone()));
    let (new, new_data) = store.rotate(Some(&id), Some("alice".into()));
    assert_ne!(new, id);
    assert_ne!(new_data.csrf, data.csrf, "sign-in issues a new CSRF token");
    assert_eq!(store.load(&id), None);
    store.destroy(&new);
    assert_eq!(store.load(&new), None);
}

#[test]
fn custom_store_works_outside_a_runtime() {
    store_round_trip(&SessionStore::custom(Remote(MemoryBackend::new(None))));
}

#[tokio::test(flavor = "current_thread")]
async fn custom_store_works_on_a_single_threaded_runtime() {
    store_round_trip(&SessionStore::custom(Remote(MemoryBackend::new(None))));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn custom_store_works_on_a_multi_threaded_runtime() {
    let store = SessionStore::custom(Remote(MemoryBackend::new(None)));
    let tasks: Vec<_> = (0..8)
        .map(|_| {
            let store = store.clone();
            tokio::spawn(async move { store_round_trip(&store) })
        })
        .collect();
    for t in tasks {
        t.await.unwrap();
    }
}

#[test]
fn store_refuses_malformed_ids_before_the_backend() {
    struct Refuse;
    impl SessionBackend for Refuse {
        fn get<'a>(&'a self, _: &'a str, _: Duration) -> BoxFut<'a, Result<Option<SessionData>, BackendError>> {
            panic!("malformed id reached the backend")
        }
        fn put<'a>(&'a self, _: &'a str, _: &'a SessionData, _: Duration) -> BoxFut<'a, Result<(), BackendError>> {
            panic!("malformed id reached the backend")
        }
        fn delete<'a>(&'a self, _: &'a str) -> BoxFut<'a, Result<(), BackendError>> {
            panic!("malformed id reached the backend")
        }
    }
    let store = SessionStore::custom(Refuse);
    for id in ["", "a b", "x:*", "id\r\nDEL", &"a".repeat(129)] {
        assert_eq!(store.load(id), None);
        store.destroy(id);
    }
}

#[test]
fn a_failing_backend_reads_as_signed_out() {
    struct Down;
    impl SessionBackend for Down {
        fn get<'a>(&'a self, _: &'a str, _: Duration) -> BoxFut<'a, Result<Option<SessionData>, BackendError>> {
            Box::pin(async { Err("connection refused".into()) })
        }
        fn put<'a>(&'a self, _: &'a str, _: &'a SessionData, _: Duration) -> BoxFut<'a, Result<(), BackendError>> {
            Box::pin(async { Err("connection refused".into()) })
        }
        fn delete<'a>(&'a self, _: &'a str) -> BoxFut<'a, Result<(), BackendError>> {
            Box::pin(async { Err("connection refused".into()) })
        }
    }
    let store = SessionStore::custom(Down);
    let (id, _) = store.create(Some("alice".into()));
    assert_eq!(store.load(&id), None);
}

#[test]
fn cookie_policy_writes_domain_and_lifetime() {
    let policy = CookiePolicy::new("web_sid").domain(".lvh.me").max_age(Duration::from_secs(3600));
    let header = policy.header("abc", true);
    assert!(header.starts_with("web_sid=abc;"), "{header}");
    assert!(header.contains("Domain=.lvh.me") && header.contains("Max-Age=3600") && header.contains("Secure"), "{header}");
    let clear = policy.clear();
    assert!(clear.contains("Domain=.lvh.me") && clear.contains("Max-Age=0") && !clear.contains("Secure"), "{clear}");
}

#[test]
fn session_values_survive_and_logout_user_drops_every_session() {
    let store = SessionStore::default();
    let app = Arc::new(());
    let ctx = RequestContext::new(app.clone(), store.clone(), None, None, true, &[], None, crate::SocketHub::default(), Default::default());
    ctx.login("ada");
    ctx.insert("profile", "ada-1").unwrap();
    ctx.insert("roles", "admin").unwrap();
    let id = ctx.session_id().unwrap();
    let again = RequestContext::new(app, store.clone(), Some(&format!("{COOKIE_NAME}={id}")), None, false, &[], None, crate::SocketHub::default(), Default::default());
    assert_eq!(again.get("profile").as_deref(), Some("ada-1"));
    assert_eq!(again.get("roles").as_deref(), Some("admin"));
    assert!(again.insert("too-big", "x".repeat(5000)).is_err());
    let (other, _) = store.create(Some("ada".into()));
    let (bea, _) = store.create(Some("bea".into()));
    again.logout_user("ada");
    assert!(store.load(&id).is_none());
    assert!(store.load(&other).is_none());
    assert!(store.load(&bea).is_some());
    assert!(again.insert("too-big", "x".repeat(5000)).is_err());
}

#[test]
fn named_cookies_are_separate_sessions() {
    let store = SessionStore::default();
    let cookies = [CookiePolicy::new("web_sid").domain(".lvh.me"), CookiePolicy::new("admin_sid")];
    let ctx = RequestContext::new(Arc::new(()), store, None, None, true, &cookies, Some("romance.lvh.me".into()), crate::SocketHub::default(), Default::default());
    assert_eq!(ctx.host(), Some("romance.lvh.me"));
    ctx.login("ada");
    ctx.login_cookie("admin_sid", "mod").unwrap();
    let set = ctx.take_set_cookies();
    assert!(set.iter().any(|c| c.starts_with("web_sid=") && c.contains("Domain=.lvh.me")), "{set:?}");
    assert!(set.iter().any(|c| c.starts_with("admin_sid=") && !c.contains("Domain=")), "{set:?}");
    assert!(ctx.user_cookie("nope").is_err());
}

#[test]
fn idle_timeout_is_configurable() {
    let store = SessionStore::default().with_idle_timeout(Duration::from_millis(20));
    assert_eq!(SessionStore::default().idle_timeout(), DEFAULT_IDLE_TIMEOUT);
    let (id, _) = store.create(None);
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(store.load(&id), None);
}

// ---- Two instances, one backend -------------------------------------------

fn cookie_id(set_cookie: &str) -> String {
    let rest = set_cookie.strip_prefix(&format!("{COOKIE_NAME}=")).unwrap();
    rest.split(';').next().unwrap().to_owned()
}

/// Signs in through one store's request context and checks the other store
/// sees it: the second "instance" never saw the sign-in.
fn two_instances_share_a_sign_in(a: SessionStore, b: SessionStore) {
    let app = Arc::new(());

    // An anonymous visit to instance A gets a CSRF token.
    let visit = RequestContext::new(app.clone(), a.clone(), None, None, true, &[], None, crate::SocketHub::default(), Default::default());
    let csrf = visit.csrf_token();
    let anon = cookie_id(&visit.take_set_cookies()[0]);

    // The sign-in post lands on instance B, which checks A's token.
    let cookie = format!("{COOKIE_NAME}={anon}");
    let post = RequestContext::new(app.clone(), b.clone(), Some(&cookie), None, true, &[], None, crate::SocketHub::default(), Default::default());
    assert!(post.check_csrf(Some(&csrf)), "B accepts A's CSRF token");
    assert!(!post.check_csrf(Some(&random_token())));
    post.login("alice");
    let set_cookie = post.take_set_cookies().into_iter().next().unwrap();
    assert!(set_cookie.contains("HttpOnly") && set_cookie.contains("Secure"));
    let signed_in = cookie_id(&set_cookie);
    assert_ne!(signed_in, anon, "the id rotates at sign-in");
    assert!(!set_cookie.contains("alice"), "the cookie holds only the id");

    // The next page lands on A again.
    let cookie = format!("{COOKIE_NAME}={signed_in}");
    let page = RequestContext::new(app.clone(), a.clone(), Some(&cookie), None, true, &[], None, crate::SocketHub::default(), Default::default());
    assert_eq!(page.user().unwrap().id, "alice");
    let old = format!("{COOKIE_NAME}={anon}");
    let replay = RequestContext::new(app.clone(), a.clone(), Some(&old), None, true, &[], None, crate::SocketHub::default(), Default::default());
    assert!(replay.user().is_none(), "the pre-sign-in id is dead everywhere");

    // Signing out on A signs out on B.
    page.logout();
    let after = RequestContext::new(app, b, Some(&cookie), None, true, &[], None, crate::SocketHub::default(), Default::default());
    assert!(after.user().is_none());
}

#[test]
fn two_stores_on_one_backend_share_a_sign_in() {
    let shared = Arc::new(Remote(MemoryBackend::new(None)));
    two_instances_share_a_sign_in(SessionStore::custom(shared.clone()), SessionStore::custom(shared));
}

// ---- Redis: run with PERK_TEST_REDIS_URL and --ignored -------------------

#[cfg(feature = "redis")]
mod redis {
    use super::*;

    fn url() -> String {
        std::env::var("PERK_TEST_REDIS_URL")
            .ok()
            .filter(|url| !url.trim().is_empty())
            .expect("set PERK_TEST_REDIS_URL to a running test Redis instance")
    }

    /// A prefix per test run, so runs and tests never see each other's keys.
    fn backend(url: &str, prefix: &str) -> RedisSessions {
        RedisSessions::new(url).unwrap().with_prefix(prefix)
    }

    #[tokio::test]
    #[ignore = "requires a live Redis server and PERK_TEST_REDIS_URL"]
    async fn redis_backend_keeps_the_contract() {
        let url = url();
        let prefix = format!("perk_test:{}:", random_token());
        backend_contract(&backend(&url, &prefix)).await;
    }

    #[test]
    #[ignore = "requires a live Redis server and PERK_TEST_REDIS_URL"]
    fn two_redis_stores_share_a_sign_in() {
        let url = url();
        let prefix = format!("perk_test:{}:", random_token());
        // Two backends with their own connections: two processes, in effect.
        two_instances_share_a_sign_in(
            SessionStore::custom(backend(&url, &prefix)),
            SessionStore::custom(backend(&url, &prefix)),
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "requires a live Redis server and PERK_TEST_REDIS_URL"]
    async fn redis_store_from_a_runtime() {
        let url = url();
        let store = SessionStore::redis(&url).unwrap();
        store_round_trip(&store);
        let other = SessionStore::custom(backend(&url, "other_app:"));
        let (id, _) = store.create(Some("alice".into()));
        assert_eq!(other.load(&id), None, "prefixes keep apps apart");
        store.destroy(&id);
    }

    #[test]
    fn unreachable_redis_reads_as_signed_out() {
        let store = SessionStore::redis("redis://127.0.0.1:1").unwrap();
        let (id, _) = store.create(Some("alice".into()));
        assert_eq!(store.load(&id), None);
    }

    #[test]
    fn bad_url_is_refused_up_front() {
        assert!(SessionStore::redis("not a url").is_err());
    }
}
