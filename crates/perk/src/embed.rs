//! Single-process, single-use launches for private HTTPS documents.
//!
//! Use the same session store as the app. A native-only resolver issues a grant
//! after checking access. An HTTPS POST consumes it, returning just a scoped
//! cookie. Check the cookie and application permissions on every request.
//! For multiple workers implement the same exchange using an atomic shared
//! store. Neither launch grants nor cookies should be logged or cached.

use crate::{Error, RequestContext, SessionStore, constant_time_eq, random_token};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const GRANT: Duration = Duration::from_secs(30);
const SESSION: Duration = Duration::from_secs(300);
const COOKIE: &str = "__Host-perk-embed";

/// Trusted server-side identifiers. Never derive the origin from an unchecked
/// Host header. The document and site must match on all subsequent requests.
#[derive(Clone, PartialEq, Eq)]
pub struct EmbedTarget {
    pub origin: String,
    pub site: String,
    pub document: String,
}

#[derive(Clone)]
struct Ticket {
    target: EmbedTarget,
    parent: String,
    user: String,
    profile: Option<String>,
    csrf: Option<String>,
    expires: Instant,
}

/// A document identity, valid for this request only. Recheck access to the
/// resource with this user and profile, including for collaboration sockets.
pub struct EmbedIdentity {
    pub user: String,
    pub profile: Option<String>,
    csrf: String,
}

impl EmbedIdentity {
    /// Embed in a same-origin form. Never expose the session cookie to script.
    pub fn csrf_token(&self) -> &str {
        &self.csrf
    }

    /// Also check the Origin header before accepting a state change.
    pub fn check_csrf(&self, submitted: &str) -> bool {
        constant_time_eq(&self.csrf, submitted)
    }
}

#[derive(Clone)]
pub struct EmbedSessions {
    sessions: SessionStore,
    profile_key: Option<String>,
    tickets: Arc<Mutex<HashMap<String, Ticket>>>,
}

impl EmbedSessions {
    pub fn new(sessions: SessionStore) -> Self {
        Self {
            sessions,
            profile_key: None,
            tickets: Default::default(),
        }
    }

    /// Invalidate access when the named primary session value changes.
    pub fn with_profile_key(mut self, key: impl Into<String>) -> Self {
        self.profile_key = Some(key.into());
        self
    }

    /// Issue only after the server has authorised this document. The return
    /// value belongs in a native data projection with Cache-Control: no-store.
    pub fn issue<S>(&self, ctx: &RequestContext<S>, target: EmbedTarget) -> Result<String, Error> {
        let user = ctx.require_user()?;
        self.insert(
            ctx.session_id().ok_or(Error::Unauthorized)?,
            user.id,
            target,
        )
    }

    fn insert(&self, parent: String, user: String, target: EmbedTarget) -> Result<String, Error> {
        let uri: axum::http::Uri = target.origin.parse().map_err(|_| Error::Forbidden)?;
        if uri.scheme_str() != Some("https")
            || uri.host().is_none()
            || uri
                .authority()
                .is_none_or(|a| a.as_str().contains('@') || target.origin != format!("https://{a}"))
            || target.site.is_empty()
            || target.document.is_empty()
        {
            return Err(Error::Forbidden);
        }
        let session = self.sessions.load(&parent).ok_or(Error::Unauthorized)?;
        if session.user_id.as_ref() != Some(&user) {
            return Err(Error::Unauthorized);
        }
        let profile = self
            .profile_key
            .as_ref()
            .and_then(|k| session.values.get(k))
            .cloned();
        let grant = random_token();
        let mut tickets = self.tickets.lock().unwrap();
        let now = Instant::now();
        tickets.retain(|_, t| t.expires > now);
        if tickets.len() >= 8192 {
            return Err(Error::Upstream("embed capacity exhausted".into()));
        }
        tickets.insert(
            grant.clone(),
            Ticket {
                target,
                parent,
                user,
                profile,
                csrf: None,
                expires: now + GRANT,
            },
        );
        Ok(grant)
    }

    fn valid(&self, ticket: &Ticket, target: &EmbedTarget) -> bool {
        &ticket.target == target
            && ticket.expires > Instant::now()
            && self.sessions.load(&ticket.parent).is_some_and(|s| {
                s.user_id.as_ref() == Some(&ticket.user)
                    && self.profile_key.as_ref().and_then(|k| s.values.get(k))
                        == ticket.profile.as_ref()
            })
    }

    /// Call only from a dedicated HTTPS POST accepting a form field named
    /// `grant`. The response has no body, redirect or parent session token.
    pub fn exchange(&self, grant: &str, target: &EmbedTarget) -> Response {
        let deny =
            || (StatusCode::FORBIDDEN, [(header::CACHE_CONTROL, "no-store")]).into_response();
        // Validate the parent without holding the map lock across a session
        // backend call. Recheck membership at the atomic grant-to-cookie swap
        // so concurrent exchanges and revocation cannot resurrect a ticket.
        let Some(ticket) = self.tickets.lock().unwrap().get(grant).cloned() else {
            return deny();
        };
        if ticket.csrf.is_some() || !self.valid(&ticket, target) {
            return deny();
        }
        let cookie = random_token();
        let csrf = random_token();
        {
            let mut tickets = self.tickets.lock().unwrap();
            let Some(mut current) = tickets.remove(grant) else {
                return deny();
            };
            let now = Instant::now();
            if current.expires <= now {
                return deny();
            }
            current.csrf = Some(csrf);
            current.expires = now + SESSION;
            tickets.insert(cookie.clone(), current);
        }
        let value = format!(
            "{COOKIE}={cookie}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age={}",
            SESSION.as_secs()
        );
        (
            StatusCode::NO_CONTENT,
            [
                (header::SET_COOKIE, value),
                (header::CACHE_CONTROL, "no-store".to_owned()),
            ],
        )
            .into_response()
    }

    /// Validate the current document, parent login, expiry and optional profile.
    pub fn identity(&self, headers: &HeaderMap, target: &EmbedTarget) -> Option<EmbedIdentity> {
        let mut values = headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|s| s.split(';'))
            .filter_map(|v| v.trim().split_once('='))
            .filter(|(key, _)| *key == COOKIE);
        let (_, key) = values.next()?;
        if values.next().is_some() {
            return None;
        }
        let ticket = self.tickets.lock().unwrap().get(key)?.clone();
        if !self.valid(&ticket, target) {
            return None;
        }
        Some(EmbedIdentity {
            user: ticket.user,
            profile: ticket.profile,
            csrf: ticket.csrf?,
        })
    }

    /// Call when the application revokes access to a document.
    pub fn revoke(&self, user: &str, target: &EmbedTarget) {
        self.tickets
            .lock()
            .unwrap()
            .retain(|_, t| t.user != user || &t.target != target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> EmbedTarget {
        EmbedTarget {
            origin: "https://embed.example.org".into(),
            site: "one".into(),
            document: "item".into(),
        }
    }

    #[test]
    fn authenticated_launch_checks_the_active_profile_on_every_request() {
        let store = SessionStore::default();
        let (id, mut session) = store.create(Some("reader".into()));
        session.values.insert("profile".into(), "one".into());
        store.update(&id, &session);
        let grants = EmbedSessions::new(store.clone()).with_profile_key("profile");
        let context = |token: Option<&str>| {
            RequestContext::new(
                Arc::new(()),
                store.clone(),
                None,
                token,
                true,
                &[],
                None,
                Default::default(),
                Default::default(),
            )
        };
        assert_eq!(
            grants.issue(&context(None), target()),
            Err(Error::Unauthorized)
        );
        let ctx = context(Some(&id));
        let grant = grants.issue(&ctx, target()).unwrap();
        assert!(ctx.is_personalised());
        assert_eq!(grant.len(), 64);
        let response = grants.exchange(&grant, &target());
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let raw = response.headers()[header::SET_COOKIE].to_str().unwrap();
        assert!(raw.starts_with("__Host-perk-embed="));
        assert!(raw.ends_with("; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=300"));
        let mut headers = HeaderMap::new();
        let pair = raw.split(';').next().unwrap();
        headers.insert(header::COOKIE, pair.parse().unwrap());
        let identity = grants.identity(&headers, &target()).unwrap();
        assert_eq!(identity.profile.as_deref(), Some("one"));
        session.values.insert("profile".into(), "two".into());
        store.update(&id, &session);
        assert!(grants.identity(&headers, &target()).is_none());
    }

    #[test]
    fn exactly_one_exchange_and_distinct_cookie_with_parent_revocation() {
        let parent = SessionStore::default();
        let (id, _) = parent.create(Some("member".into()));
        let store = EmbedSessions::new(parent.clone());
        let grant = store.insert(id.clone(), "member".into(), target()).unwrap();
        let responses = std::thread::scope(|s| {
            let job = s.spawn(|| store.exchange(&grant, &target()));
            [store.exchange(&grant, &target()), job.join().unwrap()]
        });
        assert_eq!(
            responses
                .iter()
                .filter(|r| r.status() == StatusCode::FORBIDDEN)
                .count(),
            1
        );
        let success = responses
            .iter()
            .find(|r| r.status() == StatusCode::NO_CONTENT)
            .unwrap();
        let cookie = success.headers()[header::SET_COOKIE].to_str().unwrap();
        assert!(!cookie.contains(&grant) && !cookie.contains(&id));
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            cookie.split(';').next().unwrap().parse().unwrap(),
        );
        let identity = store.identity(&headers, &target()).unwrap();
        assert!(identity.check_csrf(identity.csrf_token()));
        assert!(!identity.check_csrf(&id));
        for wrong in [
            EmbedTarget {
                site: "two".into(),
                ..target()
            },
            EmbedTarget {
                document: "other".into(),
                ..target()
            },
            EmbedTarget {
                origin: "https://other.example.org".into(),
                ..target()
            },
        ] {
            assert!(store.identity(&headers, &wrong).is_none());
        }
        parent.destroy(&id);
        assert!(store.identity(&headers, &target()).is_none());
    }

    #[test]
    fn expired_grants_and_switched_profiles_fail_closed() {
        let parent = SessionStore::default();
        let (id, mut session) = parent.create(Some("member".into()));
        let store = EmbedSessions::new(parent.clone()).with_profile_key("profile");
        let issue = || store.insert(id.clone(), "member".into(), target()).unwrap();
        let expired = issue();
        store
            .tickets
            .lock()
            .unwrap()
            .get_mut(&expired)
            .unwrap()
            .expires = Instant::now();
        assert_eq!(
            store.exchange(&expired, &target()).status(),
            StatusCode::FORBIDDEN
        );
        let stale = issue();
        session.values.insert("profile".into(), "other".into());
        parent.update(&id, &session);
        assert_eq!(
            store.exchange(&stale, &target()).status(),
            StatusCode::FORBIDDEN
        );
        let revoked = issue();
        store.revoke("member", &target());
        assert_eq!(
            store.exchange(&revoked, &target()).status(),
            StatusCode::FORBIDDEN
        );
    }
}
