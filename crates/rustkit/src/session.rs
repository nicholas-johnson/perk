//! Server-side sessions identified by an opaque cookie.
//!
//! [`SessionStore`] owns the policy: random ids, CSRF tokens, rotation at
//! sign-in and the idle timeout. Where sessions live is a [`SessionBackend`]:
//!
//! - the default keeps them in this process's memory;
//! - [`SessionStore::persistent`] also writes them to a file, so a restart
//!   keeps them;
//! - [`SessionStore::redis`] (cargo feature `redis`) shares them between
//!   processes;
//! - [`SessionStore::custom`] takes any other backend, such as a database
//!   table.
//!
//! Whatever the backend, the cookie holds only the session id. The user id and
//! the CSRF token stay on the server.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::app::BoxFut;

mod bridge;
#[cfg(feature = "redis")]
mod redis;

#[cfg(feature = "redis")]
pub use self::redis::RedisSessions;

pub const COOKIE_NAME: &str = "rk_session";

/// Sessions not used for this long are gone.
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(12 * 60 * 60);

/// What the server keeps for one session. None of it goes in the cookie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionData {
    /// The signed-in user, or `None` for an anonymous session (one that only
    /// holds a CSRF token).
    pub user_id: Option<String>,
    pub csrf: String,
}

/// An error a backend reports. The store logs it and fails closed: a session
/// that can't be read is treated as missing.
pub type BackendError = Box<dyn std::error::Error + Send + Sync>;

/// Where sessions are kept. Implement it to keep them somewhere Rust-kit has
/// no backend for, then pass it to [`SessionStore::custom`].
///
/// Ids are opaque strings the store generated. A backend stores and returns
/// them as they are; it never makes one up. `idle` is the store's idle
/// timeout: a session that has not been read or written for that long must
/// not be returned again.
pub trait SessionBackend: Send + Sync + 'static {
    /// The session under `id`, unless it is missing or has been idle for
    /// longer than `idle`. A hit restarts its idle clock.
    fn get<'a>(&'a self, id: &'a str, idle: Duration) -> BoxFut<'a, Result<Option<SessionData>, BackendError>>;

    /// Stores `data` under `id`, replacing anything there, and starts its
    /// idle clock.
    fn put<'a>(&'a self, id: &'a str, data: &'a SessionData, idle: Duration) -> BoxFut<'a, Result<(), BackendError>>;

    /// Removes the session under `id`. Removing a missing session is not an
    /// error.
    fn delete<'a>(&'a self, id: &'a str) -> BoxFut<'a, Result<(), BackendError>>;

    /// Replaces the session under `old` (when there is one) with `data` under
    /// `new`. This is how a sign-in changes the id. Backends that can do both
    /// steps atomically should override it; the default deletes, then puts.
    fn rotate<'a>(
        &'a self,
        old: Option<&'a str>,
        new: &'a str,
        data: &'a SessionData,
        idle: Duration,
    ) -> BoxFut<'a, Result<(), BackendError>> {
        Box::pin(async move {
            if let Some(old) = old {
                self.delete(old).await?;
            }
            self.put(new, data, idle).await
        })
    }
}

impl<T: SessionBackend + ?Sized> SessionBackend for Arc<T> {
    fn get<'a>(&'a self, id: &'a str, idle: Duration) -> BoxFut<'a, Result<Option<SessionData>, BackendError>> {
        (**self).get(id, idle)
    }
    fn put<'a>(&'a self, id: &'a str, data: &'a SessionData, idle: Duration) -> BoxFut<'a, Result<(), BackendError>> {
        (**self).put(id, data, idle)
    }
    fn delete<'a>(&'a self, id: &'a str) -> BoxFut<'a, Result<(), BackendError>> {
        (**self).delete(id)
    }
    fn rotate<'a>(
        &'a self,
        old: Option<&'a str>,
        new: &'a str,
        data: &'a SessionData,
        idle: Duration,
    ) -> BoxFut<'a, Result<(), BackendError>> {
        (**self).rotate(old, new, data, idle)
    }
}

/// Session store: the policy in front of a [`SessionBackend`]. Cloning is
/// cheap and clones share sessions.
///
/// Its methods are synchronous because the request context is. The built-in
/// memory and file backends never wait. Any other backend runs on a thread the
/// store starts for it, and the calling task blocks until the backend answers
/// (via `tokio::task::block_in_place` on a multi-threaded runtime, so other
/// tasks keep running).
#[derive(Clone)]
pub struct SessionStore {
    backend: Arc<dyn SessionBackend>,
    /// `None` for the built-in backends, which are polled in place.
    bridge: Option<Arc<bridge::Bridge>>,
    idle_timeout: Duration,
}

impl Default for SessionStore {
    fn default() -> Self {
        Self::new(DEFAULT_IDLE_TIMEOUT)
    }
}

impl SessionStore {
    /// Sessions in this process's memory, expiring after `idle_timeout`
    /// without use. A restart signs everyone out.
    pub fn new(idle_timeout: Duration) -> Self {
        Self {
            backend: Arc::new(MemoryBackend::new(None)),
            bridge: None,
            idle_timeout,
        }
    }

    /// Loads sessions from `path` and saves them back whenever one is created,
    /// used, or destroyed. A missing file starts empty. A file written before
    /// `last_seen` was stored is treated as used just now.
    ///
    /// The file belongs to one process. Two processes must not share it; use
    /// a shared backend such as [`SessionStore::redis`] for that.
    pub fn persistent(path: impl Into<PathBuf>) -> Self {
        Self {
            backend: Arc::new(MemoryBackend::new(Some(path.into()))),
            bridge: None,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
        }
    }

    /// Sessions kept by an application-supplied backend, such as a database
    /// table. Pass an `Arc` to keep a handle of your own. The backend's
    /// futures run on a dedicated thread with its own Tokio runtime, so create
    /// connections lazily, on first use, rather than on the application's
    /// runtime.
    pub fn custom(backend: impl SessionBackend) -> Self {
        Self {
            backend: Arc::new(backend),
            bridge: Some(Arc::new(bridge::Bridge::start())),
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
        }
    }

    /// Sessions in Redis (or anything that speaks its protocol, such as
    /// Valkey), shared by every process that uses the same server and key
    /// prefix. `url` is a `redis://` or `rediss://` URL. Nothing connects
    /// until the first request needs a session.
    #[cfg(feature = "redis")]
    pub fn redis(url: &str) -> Result<Self, BackendError> {
        Ok(Self::custom(RedisSessions::new(url)?))
    }

    /// Changes how long a session may go unused before it expires.
    pub fn with_idle_timeout(mut self, idle_timeout: Duration) -> Self {
        self.idle_timeout = idle_timeout;
        self
    }

    pub fn idle_timeout(&self) -> Duration {
        self.idle_timeout
    }

    fn run<T, F>(&self, op: impl FnOnce(Arc<dyn SessionBackend>, Duration) -> F) -> T
    where
        T: Send + 'static,
        F: Future<Output = T> + Send + 'static,
    {
        let fut = op(self.backend.clone(), self.idle_timeout);
        match &self.bridge {
            Some(bridge) => bridge.run(fut),
            None => bridge::poll_ready(fut),
        }
    }

    /// The session for a cookie's id, restarting its idle clock.
    pub fn load(&self, id: &str) -> Option<SessionData> {
        if !plausible_id(id) {
            return None;
        }
        let id = id.to_owned();
        self.run(|backend, idle| async move { backend.get(&id, idle).await })
            .unwrap_or_else(|e| {
                eprintln!("rustkit: couldn't read a session: {e}");
                None
            })
    }

    /// Creates a session and returns its id.
    pub fn create(&self, user_id: Option<String>) -> (String, SessionData) {
        self.rotate(None, user_id)
    }

    /// Replaces the session `old` (if any) with a new one under a fresh id and
    /// with a fresh CSRF token. Signing in goes through here, so an id an
    /// attacker planted before sign-in is worthless after it.
    pub fn rotate(&self, old: Option<&str>, user_id: Option<String>) -> (String, SessionData) {
        let id = random_token();
        let data = SessionData {
            user_id,
            csrf: random_token(),
        };
        let old = old.filter(|o| plausible_id(o)).map(str::to_owned);
        let (new, saved) = (id.clone(), data.clone());
        let stored = self.run(|backend, idle| async move {
            backend.rotate(old.as_deref(), &new, &saved, idle).await
        });
        if let Err(e) = stored {
            eprintln!("rustkit: couldn't save a session: {e}");
        }
        (id, data)
    }

    pub fn destroy(&self, id: &str) {
        if !plausible_id(id) {
            return;
        }
        let id = id.to_owned();
        if let Err(e) = self.run(|backend, _| async move { backend.delete(&id).await }) {
            eprintln!("rustkit: couldn't delete a session: {e}");
        }
    }
}

/// Ids the store issues are 64 hex digits. Anything far from that shape is
/// refused before it reaches a backend (a key in Redis, say). The bound is
/// loose so files from earlier versions keep loading.
fn plausible_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The built-in backend: a map in this process, optionally mirrored to a file.
/// Its futures never wait.
pub(crate) struct MemoryBackend {
    state: Mutex<MemoryState>,
    file: Option<PathBuf>,
}

struct MemoryState {
    sessions: HashMap<String, Entry>,
    last_sweep: SystemTime,
}

#[derive(Clone)]
struct Entry {
    data: SessionData,
    last_seen: SystemTime,
}

/// How often expired sessions nobody presents again are cleared out.
const SWEEP_EVERY: Duration = Duration::from_secs(60);

impl MemoryBackend {
    pub(crate) fn new(file: Option<PathBuf>) -> Self {
        let sessions = file.as_deref().map(read_sessions).unwrap_or_default();
        Self {
            state: Mutex::new(MemoryState {
                sessions,
                last_sweep: SystemTime::now(),
            }),
            file,
        }
    }

    fn save(&self, map: &HashMap<String, Entry>) {
        let Some(path) = &self.file else { return };
        let saved: HashMap<&str, SavedSession> = map
            .iter()
            .map(|(id, entry)| (id.as_str(), SavedSession::from_entry(entry)))
            .collect();
        let bytes = match serde_json::to_vec(&saved) {
            Ok(bytes) => bytes,
            Err(e) => {
                eprintln!("rustkit: couldn't encode sessions: {e}");
                return;
            }
        };
        let tmp = path.with_extension("tmp");
        let written = (|| {
            if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)?;
            }
            write_private(&tmp, &bytes)?;
            std::fs::rename(&tmp, path.as_path())
        })();
        if let Err(e) = written {
            eprintln!("rustkit: couldn't save sessions to {}: {e}", path.display());
        }
    }

    fn get_now(&self, id: &str, idle: Duration) -> Option<SessionData> {
        let mut state = self.state.lock().unwrap();
        let now = SystemTime::now();
        let entry = state.sessions.get_mut(id)?;
        if idle_expired(entry.last_seen, idle, now) {
            state.sessions.remove(id);
            self.save(&state.sessions);
            return None;
        }
        entry.last_seen = now;
        let data = entry.data.clone();
        self.save(&state.sessions);
        Some(data)
    }

    fn rotate_now(&self, old: Option<&str>, new: &str, data: &SessionData, idle: Duration) {
        let mut state = self.state.lock().unwrap();
        let now = SystemTime::now();
        if let Some(old) = old {
            state.sessions.remove(old);
        }
        if now.duration_since(state.last_sweep).unwrap_or(Duration::ZERO) >= SWEEP_EVERY {
            state.sessions.retain(|_, e| !idle_expired(e.last_seen, idle, now));
            state.last_sweep = now;
        }
        state.sessions.insert(
            new.to_owned(),
            Entry {
                data: data.clone(),
                last_seen: now,
            },
        );
        self.save(&state.sessions);
    }

    fn delete_now(&self, id: &str) {
        let mut state = self.state.lock().unwrap();
        if state.sessions.remove(id).is_some() {
            self.save(&state.sessions);
        }
    }
}

impl SessionBackend for MemoryBackend {
    fn get<'a>(&'a self, id: &'a str, idle: Duration) -> BoxFut<'a, Result<Option<SessionData>, BackendError>> {
        let found = self.get_now(id, idle);
        Box::pin(std::future::ready(Ok(found)))
    }

    fn put<'a>(&'a self, id: &'a str, data: &'a SessionData, idle: Duration) -> BoxFut<'a, Result<(), BackendError>> {
        self.rotate_now(None, id, data, idle);
        Box::pin(std::future::ready(Ok(())))
    }

    fn delete<'a>(&'a self, id: &'a str) -> BoxFut<'a, Result<(), BackendError>> {
        self.delete_now(id);
        Box::pin(std::future::ready(Ok(())))
    }

    fn rotate<'a>(
        &'a self,
        old: Option<&'a str>,
        new: &'a str,
        data: &'a SessionData,
        idle: Duration,
    ) -> BoxFut<'a, Result<(), BackendError>> {
        self.rotate_now(old, new, data, idle);
        Box::pin(std::future::ready(Ok(())))
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedSession {
    user_id: Option<String>,
    csrf: String,
    last_seen_ms: u64,
}

impl SavedSession {
    fn from_entry(entry: &Entry) -> Self {
        let last_seen_ms = entry
            .last_seen
            .duration_since(UNIX_EPOCH)
            .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
            .unwrap_or(0);
        Self {
            user_id: entry.data.user_id.clone(),
            csrf: entry.data.csrf.clone(),
            last_seen_ms,
        }
    }

    fn into_entry(self) -> Entry {
        Entry {
            data: SessionData {
                user_id: self.user_id,
                csrf: self.csrf,
            },
            last_seen: UNIX_EPOCH + Duration::from_millis(self.last_seen_ms),
        }
    }
}

fn idle_expired(last_seen: SystemTime, timeout: Duration, now: SystemTime) -> bool {
    now.duration_since(last_seen).unwrap_or(Duration::ZERO) > timeout
}

fn read_sessions(path: &Path) -> HashMap<String, Entry> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) if !bytes.is_empty() => bytes,
        Ok(_) => return HashMap::new(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return HashMap::new(),
        Err(e) => {
            eprintln!(
                "rustkit: couldn't read sessions from {}: {e}",
                path.display()
            );
            return HashMap::new();
        }
    };
    match decode_sessions(&bytes) {
        Some(map) => map,
        None => {
            eprintln!(
                "rustkit: ignoring unreadable session file {}; the next change replaces it",
                path.display()
            );
            HashMap::new()
        }
    }
}

/// Current files are a map of id to `{user_id, csrf, last_seen_ms}`.
/// Files written before that are a map of id to `[user_id, csrf]`.
fn decode_sessions(bytes: &[u8]) -> Option<HashMap<String, Entry>> {
    if let Ok(saved) = serde_json::from_slice::<HashMap<String, SavedSession>>(bytes) {
        return Some(
            saved
                .into_iter()
                .map(|(id, rec)| (id, rec.into_entry()))
                .collect(),
        );
    }
    let saved: HashMap<String, (Option<String>, String)> = serde_json::from_slice(bytes).ok()?;
    let now = SystemTime::now();
    Some(
        saved
            .into_iter()
            .map(|(id, (user_id, csrf))| {
                (
                    id,
                    Entry {
                        data: SessionData { user_id, csrf },
                        last_seen: now,
                    },
                )
            })
            .collect(),
    )
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    file.write_all(bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    file.sync_all()?;
    Ok(())
}

/// 256 bits from the operating system's CSPRNG, hex encoded.
pub fn random_token() -> String {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf).expect("operating system random source unavailable");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

/// Compares two secrets without exiting early on the first difference.
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

#[cfg(test)]
mod tests;
