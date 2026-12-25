//! The scoped context handed to resolvers, page renderers and actions.

use std::any::{TypeId, type_name};
use std::collections::HashMap;
use std::ops::Deref;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::http::Extensions;

use crate::error::Error;
use crate::session::{CookiePolicy, SessionData, SessionStore, check_values};

/// The signed-in user for the current request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub id: String,
}

/// Only copy application-selected types. Axum also stores routing and transport
/// state in the request, which should never travel with a cloned context.
#[derive(Default)]
pub(crate) struct RequestExtensions(HashMap<TypeId, fn(&Extensions, &mut Extensions)>);

#[derive(Clone)]
struct Registered<T> {
    value: Option<T>,
    personalised: bool,
}

impl RequestExtensions {
    pub fn register<T: Clone + Send + Sync + 'static, const PRIVATE: bool>(&mut self) {
        // A public registration must never downgrade a private one.
        let key = TypeId::of::<T>();
        if !PRIVATE && self.0.contains_key(&key) {
            return;
        }
        self.0.insert(key, |source, dest| {
            dest.insert(Registered {
                value: source.get::<T>().cloned(),
                personalised: PRIVATE,
            });
        });
    }

    pub fn capture(&self, source: &Extensions) -> Extensions {
        let mut dest = Extensions::new();
        for copy in self.0.values() {
            copy(source, &mut dest);
        }
        dest
    }
}

struct Inner<S> {
    extensions: Extensions,
    app: Arc<S>,
    store: SessionStore,
    /// Cookie 0 is the one [`RequestContext::user`] and [`RequestContext::login`] use.
    policies: Vec<CookiePolicy>,
    /// Parallel to `policies`.
    slots: Mutex<Vec<Option<(String, SessionData)>>>,
    /// Set when anything about the response depends on private request state.
    personalised: AtomicBool,
    set_cookie: Mutex<Vec<String>>,
    /// Field errors and submitted text from an action that asked to re-render.
    form_errors: Mutex<HashMap<String, String>>,
    form_values: Mutex<HashMap<String, String>>,
    secure_cookies: bool,
    build_time: bool,
    host: Option<String>,
    hub: crate::socket::SocketHub,
}

/// Per-request context. Dereferences to the application state, so a resolver
/// can write `ctx.accounts_service`. Cloning is cheap.
pub struct RequestContext<S> {
    inner: Arc<Inner<S>>,
    pub(crate) installation: Option<Arc<str>>,
    pub(crate) expected_profile: Option<Arc<str>>,
}

impl<S> Clone for RequestContext<S> {
    fn clone(&self) -> Self {
        Self { inner: self.inner.clone(), installation: self.installation.clone(), expected_profile: self.expected_profile.clone() }
    }
}

impl<S> Deref for RequestContext<S> {
    type Target = S;
    fn deref(&self) -> &S {
        &self.inner.app
    }
}

impl<S> RequestContext<S> {
    pub(crate) fn new(
        app: Arc<S>,
        store: SessionStore,
        cookie_header: Option<&str>,
        bearer: Option<&str>,
        secure_cookies: bool,
        policies: &[CookiePolicy],
        host: Option<String>,
        hub: crate::socket::SocketHub,
        extensions: Extensions,
    ) -> Self {
        let policies = if policies.is_empty() { vec![CookiePolicy::default()] } else { policies.to_vec() };
        let mut slots = Vec::with_capacity(policies.len());
        for (i, policy) in policies.iter().enumerate() {
            // A bearer token is the phone's session for the primary cookie.
            // It wins over that cookie when both are sent.
            let loaded = if i == 0 {
                bearer
                    .filter(|id| !id.is_empty())
                    .and_then(|id| store.load(id).map(|data| (id.to_owned(), data)))
                    .or_else(|| load_named(&store, cookie_header, &policy.name))
            } else {
                load_named(&store, cookie_header, &policy.name)
            };
            slots.push(loaded);
        }
        Self {
            installation: None,
            expected_profile: None,
            inner: Arc::new(Inner {
                app,
                store,
                policies,
                slots: Mutex::new(slots),
                personalised: AtomicBool::new(false),
                set_cookie: Mutex::new(Vec::new()),
                form_errors: Mutex::new(HashMap::new()),
                form_values: Mutex::new(HashMap::new()),
                secure_cookies,
                build_time: false,
                host,
                hub,
                extensions,
            }),
        }
    }

    /// A context with no request, used to prerender public routes at build time.
    pub(crate) fn for_build(app: Arc<S>) -> Self {
        Self {
            installation: None,
            expected_profile: None,
            inner: Arc::new(Inner {
                app,
                store: SessionStore::default(),
                policies: vec![CookiePolicy::default()],
                slots: Mutex::new(vec![None]),
                personalised: AtomicBool::new(false),
                set_cookie: Mutex::new(Vec::new()),
                form_errors: Mutex::new(HashMap::new()),
                form_values: Mutex::new(HashMap::new()),
                secure_cookies: false,
                build_time: true,
                extensions: Extensions::new(),
                host: None,
                hub: crate::socket::SocketHub::default(),
            }),
        }
    }

    fn touch(&self) {
        self.inner.personalised.store(true, Ordering::Relaxed);
    }

    /// Borrow a value supplied by Axum middleware and registered with
    /// [`App::request_extension`](crate::App::request_extension) or
    /// [`App::public_request_extension`](crate::App::public_request_extension).
    /// A private lookup marks the response personalised even if middleware
    /// omitted the value. Missing or unregistered values are internal errors.
    pub fn extension<T: Send + Sync + 'static>(&self) -> Result<&T, Error> {
        let name = type_name::<T>();
        if self.inner.build_time {
            return Err(Error::Internal(format!("request extension `{name}` is unavailable during prerendering")));
        }
        let entry = self.inner.extensions.get::<Registered<T>>().ok_or_else(|| {
            Error::Internal(format!("request extension `{name}` is not registered on App"))
        })?;
        if entry.personalised {
            self.touch();
        }
        entry.value.as_ref().ok_or_else(|| {
            Error::Internal(format!("middleware did not supply request extension `{name}`"))
        })
    }

    /// True once the response has read private request state or session data.
    pub fn is_personalised(&self) -> bool {
        self.inner.personalised.load(Ordering::Relaxed)
    }

    /// Check the native client's expectation against an authenticated session.
    /// Call before a private read or write. Authorise the returned profile for the resource separately.
    pub fn require_profile(&self, session_key: &str) -> Result<String, Error> {
        let user = self.require_user()?;
        let expected = self.expected_profile.as_deref().ok_or(Error::Forbidden)?;
        let id = self.session_id().ok_or(Error::Unauthorized)?;
        // Another request may have switched profiles since this request began.
        let session = self.inner.store.load(&id).ok_or(Error::Unauthorized)?;
        if session.user_id.as_deref() != Some(&user.id)
            || session.values.get(session_key).map(String::as_str) != Some(expected)
        {
            return Err(Error::Forbidden);
        }
        Ok(expected.to_owned())
    }

    /// An opt-in installation UUID reported by the native app. The client
    /// controls this value. Never use it as proof of identity or permission.
    /// Reading it makes the response private, even for a guest.
    pub fn installation_id(&self) -> Option<&str> {
        self.touch();
        self.installation.as_deref()
    }

    /// The `Host` header without a port, when the request had one.
    pub fn host(&self) -> Option<&str> {
        self.inner.host.as_deref()
    }

    pub fn user(&self) -> Option<User> {
        self.user_at(0)
    }

    /// The signed-in user for a named cookie, such as an admin session.
    pub fn user_cookie(&self, name: &str) -> Result<Option<User>, Error> {
        let index = self.cookie_index(name)?;
        Ok(self.user_at(index))
    }

    fn user_at(&self, index: usize) -> Option<User> {
        self.touch();
        let slots = self.inner.slots.lock().unwrap();
        slots.get(index).and_then(|s| s.as_ref()).and_then(|(_, d)| d.user_id.clone()).map(|id| User { id })
    }

    /// Re-read the primary session after a long poll. Recheck application
    /// permissions (and require_profile where applicable) separately.
    pub fn revalidate_user(&self) -> Result<User, Error> {
        let user = self.require_user()?;
        let key = self.inner.slots.lock().unwrap()[0].as_ref().map(|s| s.0.clone()).ok_or(Error::Unauthorized)?;
        if self.inner.store.load(&key).and_then(|data| data.user_id).as_ref() != Some(&user.id) {
            return Err(Error::Unauthorized);
        }
        Ok(user)
    }

    pub fn require_user(&self) -> Result<User, Error> {
        if self.inner.build_time {
            return Err(Error::Internal(
                "a prerendered route read the session; remove `prerender` or load this source on the client"
                    .into(),
            ));
        }
        self.user().ok_or(Error::Unauthorized)
    }

    /// The session's CSRF token, creating an anonymous session if needed.
    pub fn csrf_token(&self) -> String {
        self.touch();
        let mut slots = self.inner.slots.lock().unwrap();
        if let Some((_, d)) = slots[0].as_ref() {
            return d.csrf.clone();
        }
        let (id, data) = self.inner.store.create(None);
        let token = data.csrf.clone();
        self.queue_cookie(0, &self.inner.policies[0].header(&id, self.inner.secure_cookies));
        slots[0] = Some((id, data));
        token
    }

    pub(crate) fn check_csrf(&self, submitted: Option<&str>) -> bool {
        let slots = self.inner.slots.lock().unwrap();
        match (slots[0].as_ref(), submitted) {
            (Some((_, d)), Some(t)) => crate::session::constant_time_eq(&d.csrf, t),
            _ => false,
        }
    }

    /// The session id, when this request has one. A native client stores this
    /// and sends it back as `Authorization: Bearer`.
    pub fn session_id(&self) -> Option<String> {
        self.inner.slots.lock().unwrap()[0].as_ref().map(|(id, _)| id.clone())
    }

    /// A value stored in the primary session, such as the active profile.
    pub fn get(&self, key: &str) -> Option<String> {
        self.get_at(0, key)
    }

    /// Stores a value in the primary session. The session must already exist
    /// (a visit that rendered a form, or a sign-in).
    pub fn insert(&self, key: impl Into<String>, value: impl Into<String>) -> Result<(), Error> {
        self.insert_at(0, key.into(), value.into())
    }

    pub fn get_cookie(&self, cookie: &str, key: &str) -> Result<Option<String>, Error> {
        let index = self.cookie_index(cookie)?;
        Ok(self.get_at(index, key))
    }

    pub fn insert_cookie(&self, cookie: &str, key: impl Into<String>, value: impl Into<String>) -> Result<(), Error> {
        let index = self.cookie_index(cookie)?;
        self.insert_at(index, key.into(), value.into())
    }

    /// Signs a user in. The session id is replaced to prevent fixation.
    pub fn login(&self, user_id: impl Into<String>) {
        self.login_at(0, user_id.into());
    }

    /// Signs a user in on a named cookie configured with [`App::add_session_cookie`](crate::App::add_session_cookie).
    pub fn login_cookie(&self, name: &str, user_id: impl Into<String>) -> Result<(), Error> {
        let index = self.cookie_index(name)?;
        self.login_at(index, user_id.into());
        Ok(())
    }

    pub fn logout(&self) {
        self.logout_at(0);
    }

    pub fn logout_cookie(&self, name: &str) -> Result<(), Error> {
        let index = self.cookie_index(name)?;
        self.logout_at(index);
        Ok(())
    }

    /// Destroys every session for `user_id` and clears any cookie on this
    /// request that was that user.
    pub fn logout_user(&self, user_id: &str) {
        self.touch();
        self.inner.store.destroy_user(user_id);
        self.inner.hub.close_user(user_id);
        let mut slots = self.inner.slots.lock().unwrap();
        for index in 0..slots.len() {
            let matches = slots[index].as_ref().and_then(|(_, d)| d.user_id.as_deref()) == Some(user_id);
            if matches {
                slots[index] = None;
                self.queue_cookie(index, &self.inner.policies[index].clear());
            }
        }
    }

    fn cookie_index(&self, name: &str) -> Result<usize, Error> {
        self.inner
            .policies
            .iter()
            .position(|p| p.name == name)
            .ok_or_else(|| Error::BadRequest(format!("unknown session cookie `{name}`")))
    }

    fn login_at(&self, index: usize, user_id: String) {
        self.touch();
        let mut slots = self.inner.slots.lock().unwrap();
        let old = slots[index].take().map(|(old, _)| old);
        let (id, data) = self.inner.store.rotate(old.as_deref(), Some(user_id));
        self.queue_cookie(index, &self.inner.policies[index].header(&id, self.inner.secure_cookies));
        slots[index] = Some((id, data));
    }

    fn logout_at(&self, index: usize) {
        self.touch();
        if let Some((old, _)) = self.inner.slots.lock().unwrap()[index].take() {
            self.inner.store.destroy(&old);
        }
        self.queue_cookie(index, &self.inner.policies[index].clear());
    }

    fn get_at(&self, index: usize, key: &str) -> Option<String> {
        self.touch();
        self.inner.slots.lock().unwrap().get(index).and_then(|s| s.as_ref()).and_then(|(_, d)| d.values.get(key).cloned())
    }

    fn insert_at(&self, index: usize, key: String, value: String) -> Result<(), Error> {
        self.touch();
        if key.is_empty() || key.len() > 64 {
            return Err(Error::BadRequest("invalid session key".into()));
        }
        let mut slots = self.inner.slots.lock().unwrap();
        let Some((id, data)) = slots.get_mut(index).and_then(|s| s.as_mut()) else {
            return Err(Error::BadRequest("there is no session to store that in".into()));
        };
        let mut trial = data.values.clone();
        trial.insert(key, value);
        if let Err(msg) = check_values(&trial) {
            return Err(Error::BadRequest(msg.into()));
        }
        data.values = trial;
        let (id, saved) = (id.clone(), data.clone());
        drop(slots);
        self.inner.store.update(&id, &saved);
        Ok(())
    }

    fn queue_cookie(&self, _index: usize, header: &str) {
        let name = header.split('=').next().unwrap_or("");
        let mut queued = self.inner.set_cookie.lock().unwrap();
        let prefix = format!("{name}=");
        queued.retain(|h| !h.starts_with(&prefix));
        queued.push(header.to_owned());
    }

    pub(crate) fn set_form_feedback(&self, errors: Vec<(String, String)>, values: HashMap<String, String>) {
        self.touch();
        *self.inner.form_errors.lock().unwrap() = errors.into_iter().collect();
        *self.inner.form_values.lock().unwrap() = values;
    }

    /// One submitted value or field error. `which` is `error` or `value`.
    /// Missing keys are empty, so `{#if feedback.email}` is false until an
    /// action sends that field back.
    pub fn form_field(&self, which: &str, key: &str) -> String {
        self.touch();
        let map = if which == "error" { &self.inner.form_errors } else { &self.inner.form_values };
        map.lock().unwrap().get(key).cloned().unwrap_or_default()
    }

    pub fn form_errors(&self) -> HashMap<String, String> {
        self.touch();
        self.inner.form_errors.lock().unwrap().clone()
    }

    pub fn form_values(&self) -> HashMap<String, String> {
        self.touch();
        self.inner.form_values.lock().unwrap().clone()
    }

    pub(crate) fn take_set_cookies(&self) -> Vec<String> {
        std::mem::take(&mut *self.inner.set_cookie.lock().unwrap())
    }
}

fn load_named(store: &SessionStore, header: Option<&str>, name: &str) -> Option<(String, SessionData)> {
    header.and_then(|h| cookie_value(h, name)).and_then(|id| store.load(id).map(|data| (id.to_owned(), data)))
}

fn cookie_value<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    header.split(';').find_map(|pair| {
        let (k, v) = pair.trim().split_once('=')?;
        (k == name).then_some(v)
    })
}
