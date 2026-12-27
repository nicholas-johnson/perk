//! Turns a compiled manifest plus application actions into an HTTP service.

use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::FromRequest;
use tower::ServiceExt;
use axum::body::Body;
use axum::http::{Extensions, HeaderMap, HeaderValue, Response, StatusCode, header};
use axum::routing::{get, post};

use crate::context::{RequestContext, RequestExtensions};
use crate::data::{Client, Data, RouteInput};
use crate::error::Error;
use crate::js::escape;
use crate::session::{CookiePolicy, SessionStore};

#[path = "guards.rs"]
pub mod guards;
use guards::{MatchedRoute, RouteKind};

#[path = "enhanced.rs"]
mod enhanced;

pub type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A rendered page plus the timings the renderer measured.
pub struct Page {
    /// Ordered or parallel response body when streaming. Buffered pages set this to None.
    pub stream: Option<crate::HtmlStream>,
    pub html: String,
    /// Wall time spent waiting on resolvers (mostly upstream latency).
    pub sources_time: Duration,
    /// Time spent producing HTML once the data was available.
    pub render_time: Duration,
}

pub type RenderFn<S> = for<'a> fn(&'a RequestContext<S>, &'a RouteInput) -> BoxFut<'a, Result<Page, Error>>;
/// Runs a page's sources for `{route}/__data.json`. With `?__only=a,b` in the
/// input's query it runs those sources; otherwise the ones the HTML loads.
pub type DataFn<S> = for<'a> fn(&'a RequestContext<S>, &'a RouteInput) -> BoxFut<'a, Result<Data, Error>>;

/// One compiled route.
pub struct Route<S> {
    pub path: &'static str,
    /// Layout files relative to the routes directory, outermost first.
    pub layouts: &'static [&'static str],
    /// The dynamic segments' names, in path order. `path` has `{name}` for each,
    /// or `{*name}` for a rest segment.
    pub params: &'static [&'static str],
    /// `{name}` segments that may be absent. The router also registers the
    /// path with each combination of these removed. A missing name is `""`.
    pub optional: &'static [&'static str],
    pub prerender: bool,
    /// Canonical HTML URLs. Data URLs never carry a trailing slash.
    pub trailing_slash: &'static str,
    /// Nearest directory first. The manifest stores the root error page.
    pub error_pages: Vec<RenderFn<S>>,
    pub render: RenderFn<S>,
    /// The page's data endpoint, when it loads any source.
    pub data: Option<DataFn<S>>,
    /// The phone screen's data endpoint, when this path also has a
    /// `.native.perk` view that loads a source. `?__client=native` selects it.
    /// The default, and `?__client=web`, stay on [`Self::data`].
    pub native_data: Option<DataFn<S>>,
    /// Browser JavaScript this route loads (runtime plus page module), in bytes.
    pub js_bytes: usize,
    pub css_bytes: usize,
}

/// A phone screen compiled from `.native.perk`. The document is the widget
/// tree, initial state and style as JSON. It is not HTML.
pub struct Screen {
    pub path: &'static str,
    /// Layout files relative to the routes directory, outermost first.
    pub layouts: &'static [&'static str],
    pub params: &'static [&'static str],
    pub optional: &'static [&'static str],
    pub document: &'static str,
}

/// `__data.json` for a route that has a native screen and no web page.
pub struct NativeData<S> {
    pub path: &'static str,
    pub params: &'static [&'static str],
    pub optional: &'static [&'static str],
    pub data: DataFn<S>,
}

pub struct Asset {
    pub path: &'static str,
    pub content_type: &'static str,
    pub body: &'static str,
}

/// A public file or a content-hashed binary import, served and written as bytes.
pub struct PublicFile {
    pub path: &'static str,
    pub content_type: &'static str,
    pub body: &'static [u8],
    /// A strong validator: a hash of the body.
    pub etag: &'static str,
}

/// Everything the compiler generated for an application.
pub struct Manifest<S> {
    /// Fixed paths compiled from `+server.rs` files.
    pub endpoints: Vec<(&'static str, crate::Endpoint<S>)>,
    pub routes: Vec<Route<S>>,
    pub assets: Vec<Asset>,
    /// Files from `public/` and binary imports under `/_perk/assets/`.
    pub public: Vec<PublicFile>,
    /// Phone screens, including those that share a path with a web page.
    /// HTML routes stay in [`Self::routes`].
    pub screens: Vec<Screen>,
    /// Data endpoints for screens that have no web page.
    pub native_data: Vec<NativeData<S>>,
    /// `src/routes/404.perk`, rendered once and served for every page not found.
    pub not_found: Option<RenderFn<S>>,
    /// `src/routes/error.perk`, rendered for each HTML error other than 404.
    pub error_page: Option<RenderFn<S>>,
    /// `src/routes/404.native.perk`, the phone's not-found screen, as JSON.
    pub native_not_found: Option<&'static str>,
    /// `[build] output = "static"`: every page is prerendered, and
    /// [`App::build`] refuses anything that needs a server.
    pub static_output: bool,
}

/// A route's parameters, generated as `Params` in each page's module. Used
/// to list a dynamic route's pages with [`App::entries`].
pub trait RouteParams: Send + 'static {
    /// The route, such as `/docs/{slug}`.
    const PATTERN: &'static str;
    /// `(name, value)` for each `{name}` in the pattern.
    fn pairs(&self) -> Vec<(String, String)>;
}

type EntriesFn<S> = Arc<dyn Fn(Arc<S>) -> BoxFut<'static, Result<Vec<Vec<(String, String)>>, Error>> + Send + Sync>;
type FileFn<S> = Arc<dyn Fn(FileContext<S>) -> BoxFut<'static, Result<Vec<u8>, Error>> + Send + Sync>;

/// What a file route's function receives.
pub struct FileContext<S> {
    /// The request's context; at build time, a context with no request.
    pub ctx: RequestContext<S>,
    pages: Arc<Vec<String>>,
}

impl<S> FileContext<S> {
    /// The URL of every prerendered page, sorted, such as `/` and
    /// `/docs/caching`: what a sitemap lists.
    pub fn pages(&self) -> &[String] {
        &self.pages
    }

    /// The application state.
    pub fn state(&self) -> &S {
        &self.ctx
    }
}

struct FileRoute<S> {
    path: String,
    content_type: String,
    prerender: bool,
    f: FileFn<S>,
}

/// One file from a `multipart/form-data` body.
#[derive(Debug, Clone)]
pub struct Upload {
    pub name: String,
    pub file_name: Option<String>,
    pub content_type: Option<String>,
    pub bytes: Vec<u8>,
}

/// Submitted form fields. URL-encoded bodies have text fields only. A
/// multipart body may also carry [`Upload`]s. Either way the body is limited
/// to [`App::upload_limit`], 8 MiB unless the app raises it.
#[derive(Debug, Default, Clone)]
pub struct Form {
    pub fields: HashMap<String, String>,
    files: Vec<Upload>,
}

impl Form {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.fields.get(name).map(String::as_str)
    }

    pub fn file(&self, name: &str) -> Option<&Upload> {
        self.files.iter().find(|f| f.name == name)
    }

    pub fn files(&self) -> &[Upload] {
        &self.files
    }
}

/// Field errors from an action. The route that showed the form renders again
/// with `feedback` and `values` in scope.
#[derive(Debug, Clone)]
pub struct Invalid {
    pub errors: Vec<(String, String)>,
}

impl Invalid {
    pub fn field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self { errors: vec![(field.into(), message.into())] }
    }

    pub fn and(mut self, field: impl Into<String>, message: impl Into<String>) -> Self {
        self.errors.push((field.into(), message.into()));
        self
    }
}

/// What an action returns when the request itself was acceptable.
pub enum Outcome {
    /// Stay on the current enhanced page after saving. Plain forms and
    /// native clients follow the supplied redirect. Enhanced pages also follow
    /// it if the action changes session cookies. Use Redirect directly
    /// when changing users or navigating away.
    Success(Redirect),
    Redirect(Redirect),
    Invalid(Invalid),
}

/// [`App::action`] accepts either a redirect or an [`Outcome`].
pub trait ActionReply {
    fn into_reply(self) -> Result<Outcome, Error>;
}

impl ActionReply for Result<Redirect, Error> {
    fn into_reply(self) -> Result<Outcome, Error> {
        self.map(Outcome::Redirect)
    }
}

impl ActionReply for Result<Outcome, Error> {
    fn into_reply(self) -> Result<Outcome, Error> {
        self
    }
}

/// What an action does once it succeeds: redirect with 303 See Other.
pub struct Redirect(pub String);

impl Redirect {
    pub fn to(path: impl Into<String>) -> Self {
        Redirect(path.into())
    }
}

type ActionFn<S> = Arc<dyn Fn(RequestContext<S>, Form) -> BoxFut<'static, Result<Outcome, Error>> + Send + Sync>;
type SocketFn<S> = Arc<dyn Fn(crate::LiveSocket, RequestContext<S>) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> + Send + Sync>;
type DownloadFn<S> = Arc<dyn Fn(RequestContext<S>,String) -> BoxFut<'static, Result<(Vec<u8>,bool), Error>> + Send + Sync>;
type StreamUploadFn<S> = Arc<dyn Fn(RequestContext<S>, axum::extract::Multipart) -> BoxFut<'static, Result<(), Error>> + Send + Sync>;
type CommandFn<S> = Arc<dyn Fn(RequestContext<S>, serde_json::Value) -> BoxFut<'static, Result<serde_json::Value, Error>> + Send + Sync>;
type UploadCommandFn<S> = Arc<dyn Fn(RequestContext<S>, Form) -> BoxFut<'static, Result<serde_json::Value, Error>> + Send + Sync>;

pub struct App<S> {
    guards: guards::Rules<S>,
    extensions: RequestExtensions,
    manifest: Manifest<S>,
    state: Arc<S>,
    actions: Vec<(String, ActionFn<S>)>,
    sockets: Vec<(String, SocketFn<S>)>,
    commands: Vec<(String, CommandFn<S>)>,
    upload_commands: Vec<(String, UploadCommandFn<S>)>,
    stream_uploads: Vec<(String, StreamUploadFn<S>)>,
    downloads: Vec<(String, DownloadFn<S>)>,
    hub: crate::SocketHub,
    sessions: SessionStore,
    secure_cookies: bool,
    login_path: String,
    /// Empty means the default `perk_session` cookie. The first entry is the
    /// cookie [`RequestContext::login`](crate::RequestContext::login) sets.
    cookies: Vec<CookiePolicy>,
    /// Hosts this app answers. Empty answers every host.
    hosts: Vec<String>,
    /// Settings the app set with a builder call; [`App::configure`] leaves
    /// these alone.
    set_by_code: SetByCode,
    entries: Vec<(&'static str, EntriesFn<S>)>,
    files: Vec<FileRoute<S>>,
    allow_broken_links: bool,
    /// `[build] base`. `None` leaves root paths. `Some("")` writes relative
    /// URLs. `Some("/docs")` prefixes them. Applied by [`App::build`] only.
    base: Option<String>,
    /// `[native] min_version`: the oldest phone app this server answers.
    native_min_version: Option<String>,
    /// `[native] name`, for the message an older app shows.
    native_name: Option<String>,
    /// Maximum form body, in bytes. Default: 8 MiB.
    upload_limit: usize,
}

#[cfg(test)]
#[path = "app_config_tests.rs"]
mod config_tests;

#[derive(Default)]
struct SetByCode {
    secure_cookies: bool,
    login_path: bool,
    sessions: bool,
    cookies: bool,
    base: bool,
    native_min_version: bool,
    upload_limit: bool,
}

struct Shared<S> {
    guards: guards::Rules<S>,
    extensions: RequestExtensions,
    state: Arc<S>,
    sessions: SessionStore,
    secure_cookies: bool,
    login_path: String,
    cookies: Vec<CookiePolicy>,
    routes: Arc<Vec<Route<S>>>,
    not_found: Option<String>,
    error_page: Option<RenderFn<S>>,
    hub: crate::SocketHub,
    upload_limit: usize,
}

impl<S> Shared<S> {
    /// An error page. `404.perk` for a page not found. `error.perk` for every
    /// other HTML error, when the app has one. A failing `error.perk` falls
    /// back to the fixed page so an error page cannot loop.
    async fn error(&self, e: &Error, ctx: Option<&RequestContext<S>>) -> Response<Body> {
        if let (Some(html), Error::NotFound) = (&self.not_found, e) {
            return Response::builder()
                .status(StatusCode::NOT_FOUND)
                .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                .header(header::CACHE_CONTROL, "no-cache")
                .body(Body::from(html.clone()))
                .unwrap();
        }
        if matches!(e, Error::NotFound) {
            return error_page(e);
        }
        let Some(render) = self.error_page else {
            return error_page(e);
        };
        if matches!(e, Error::Upstream(_) | Error::Internal(_)) {
            eprintln!("perk: {e}");
        }
        let owned;
        let ctx = match ctx {
            Some(ctx) => ctx,
            None => {
                owned = self.blank_context();
                &owned
            }
        };
        let input = RouteInput {
            params: vec![("status".into(), e.status().to_string()), ("message".into(), e.public_message().into())],
            query: Vec::new(),
        };
        match render(ctx, &input).await {
            Ok(page) => html_error(page, ctx, e),
            Err(render_err) => {
                eprintln!("perk: error.perk failed: {render_err}");
                error_html(e)
            }
        }
    }

    fn blank_context(&self) -> RequestContext<S> {
        RequestContext::new(self.state.clone(), self.sessions.clone(), None, None, self.secure_cookies, &self.cookies, None, self.hub.clone(), Extensions::new())
    }
}

impl<S> Shared<S> {
    fn context(&self, headers: &HeaderMap, extensions: Extensions) -> RequestContext<S> {
        let cookie = headers.get(header::COOKIE).and_then(|v| v.to_str().ok());
        let bearer = bearer_token(headers);
        let host = request_host(headers);
        let mut ctx = RequestContext::new(self.state.clone(), self.sessions.clone(), cookie, bearer.as_deref(), self.secure_cookies, &self.cookies, host, self.hub.clone(), extensions);
        ctx.installation = native_installation(headers);
        if is_native_client(headers) && bearer.is_some() && ctx.session_id().as_deref() == bearer.as_deref() {
            let mut values = headers.get_all("perk-expected-profile").iter();
            if let Some(id) = values.next().and_then(|v| v.to_str().ok())
                && values.next().is_none() && (1..=128).contains(&id.len())
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            {
                ctx.expected_profile = Some(Arc::from(id));
            }
        }
        ctx
    }
}

/// The store for `[sessions] store = "redis"`. A missing URL or a build
/// without the `redis` feature is a start-up error, like a bad `perk.toml`.
#[cfg(feature = "redis")]
fn redis_store(url: Option<&str>) -> SessionStore {
    let Some(url) = url else {
        panic!("error: perk.toml: [sessions] store = \"redis\" needs `url`, such as url = \"redis://127.0.0.1/\"");
    };
    SessionStore::redis(url).unwrap_or_else(|e| panic!("error: perk.toml: [sessions] url: {e}"))
}

#[cfg(not(feature = "redis"))]
fn redis_store(_url: Option<&str>) -> SessionStore {
    panic!("error: perk.toml: [sessions] store = \"redis\" needs the `redis` feature: perk = {{ …, features = [\"redis\"] }}")
}

/// Summary of a static build.
pub struct BuildReport {
    pub files: Vec<String>,
    /// Links that lead nowhere, when [`App::allow_broken_links`] let the
    /// build go on.
    pub broken_links: Vec<String>,
}

/// Everything prerendering produced. Paths are root-relative URLs,
/// percent-encoded, such as `/docs/caching`.
pub struct Prerendered {
    /// `(url, html)` for every prerendered page, sorted by URL.
    pub pages: Vec<(String, String)>,
    /// `(url, json)`: the `__data.json` of each page that loads sources.
    /// Empty for `[build] output = "static"`, where nothing fetches it.
    pub data: Vec<(String, String)>,
    /// `(path, content type, body)` for every prerendered file route.
    pub files: Vec<(String, String, Vec<u8>)>,
    /// `404.perk`, if the app has one.
    pub not_found: Option<String>,
    /// Links to nothing, or to an anchor their page does not have.
    pub broken_links: Vec<String>,
}

impl<S: Send + Sync + 'static> App<S> {
    /// Make an Axum extension available to [`RequestContext::extension`].
    /// Reading it marks the response private. Use an `Arc<T>` for large values.
    pub fn request_extension<T: Clone + Send + Sync + 'static>(mut self) -> Self {
        self.extensions.register::<T, true>();
        self
    }

    /// Register an extension whose reads allow shared caching. Use only for
    /// values safe to share across all visitors to the same URL. A private
    /// registration for the same type takes precedence in either order.
    pub fn public_request_extension<T: Clone + Send + Sync + 'static>(mut self) -> Self {
        self.extensions.register::<T, false>();
        self
    }

    pub fn new(manifest: Manifest<S>, state: S) -> Self {
        Self {
            manifest,
            state: Arc::new(state),
            guards: guards::Rules::new(),
            extensions: RequestExtensions::default(),
            actions: Vec::new(),
            sockets: Vec::new(),
            commands: Vec::new(),
            upload_commands: Vec::new(),
            stream_uploads: Vec::new(),
            downloads: Vec::new(),
            hub: crate::SocketHub::default(),
            sessions: match crate::dev::session_file() {
                Some(path) => SessionStore::persistent(path),
                None => SessionStore::default(),
            },
            secure_cookies: true,
            login_path: "/login".into(),
            cookies: Vec::new(),
            hosts: Vec::new(),
            set_by_code: SetByCode::default(),
            entries: Vec::new(),
            files: Vec::new(),
            allow_broken_links: false,
            base: None,
            native_min_version: None,
            native_name: None,
            upload_limit: default_upload_limit(),
        }
    }

    /// Applies `perk.toml`: `[server]`, `[sessions]` and `[native]
    /// min_version` for the running app, and `[build] base` for
    /// [`App::build`]. Usually from
    /// [`config!`](crate::config!). A builder call such as
    /// [`App::secure_cookies`] wins over the file, whether it comes before
    /// or after this.
    ///
    /// ```ignore
    /// let config = perk::config!()?;
    /// let app = perk::App::new(generated::manifest(), state).configure(&config);
    /// ```
    pub fn configure(mut self, config: &crate::Config) -> Self {
        if !self.set_by_code.secure_cookies
            && let Some(on) = config.server.secure_cookies
        {
            self.secure_cookies = on;
        }
        if !self.set_by_code.login_path {
            self.login_path = config.server.login_path.clone();
        }
        if !self.set_by_code.upload_limit {
            self.upload_limit = usize::try_from(config.server.upload_limit).unwrap_or(usize::MAX);
        }
        // Under `perk dev` the dev session file stays in charge.
        if !self.set_by_code.base {
            self.base = config.build.base.clone();
        }
        if !self.set_by_code.cookies {
            self.cookies = policies_from(&config.sessions);
        }
        if !self.set_by_code.native_min_version {
            self.native_min_version = config.native.min_version.clone();
        }
        self.native_name = config.native.name.clone();
        if !self.set_by_code.sessions && crate::dev::session_file().is_none() {
            let store = match config.sessions.store {
                crate::config::StoreKind::Memory => SessionStore::default(),
                crate::config::StoreKind::File => SessionStore::persistent(&config.sessions.path),
                crate::config::StoreKind::Redis => redis_store(config.sessions.url.as_deref()),
            };
            self.sessions = match config.sessions.idle_minutes {
                Some(m) => store.with_idle_timeout(Duration::from_secs(m * 60)),
                None => store,
            };
        }
        self
    }

    /// Whether session cookies carry `Secure`. Leave on outside local development.
    pub fn secure_cookies(mut self, on: bool) -> Self {
        self.secure_cookies = on;
        self.set_by_code.secure_cookies = true;
        self
    }

    /// Maximum size of a form body, text and files together, in bytes.
    /// Default 8 MiB. `[server] upload_limit` sets the same number; this call
    /// wins over the file. A [`command`](App::command) body stays at 1 MiB.
    pub fn upload_limit(mut self, bytes: usize) -> Self {
        self.upload_limit = bytes;
        self.set_by_code.upload_limit = true;
        self
    }

    pub fn login_path(mut self, path: impl Into<String>) -> Self {
        self.login_path = path.into();
        self.set_by_code.login_path = true;
        self
    }

    /// The oldest phone app this server answers, such as `"1.2.0"`. An
    /// older app gets `426` with a message, and shows "update required"
    /// in place of every screen. Browsers are not affected.
    ///
    /// Raise it when a release changes what an action or a source means
    /// in a way an app already on a phone would get wrong. This is
    /// `[native] min_version` in `perk.toml`.
    ///
    /// # Panics
    ///
    /// When `version` is not one to three numbers joined by dots.
    pub fn native_min_version(mut self, version: impl Into<String>) -> Self {
        let version = version.into();
        assert!(crate::config::parse_version(&version).is_some(), "native_min_version takes one to three numbers joined by dots, such as \"1.2.0\", and got {version:?}");
        self.native_min_version = Some(version);
        self.set_by_code.native_min_version = true;
        self
    }

    /// Every phone screen as one JSON document: what `perk native` puts
    /// inside the app, and what a debug app reads again from `perk dev`
    /// after a rebuild. The compiler writes the same text to
    /// `perk_native/screens.json` in the build's output directory.
    pub fn native_screens(&self) -> String {
        let names = |list: &[&str]| serde_json::to_string(list).expect("names are text");
        let screens: Vec<String> = self
            .manifest
            .screens
            .iter()
            .map(|s| format!("{{\"path\":{},\"params\":{},\"optional\":{},\"document\":{}}}", serde_json::Value::from(s.path), names(s.params), names(s.optional), s.document))
            .collect();
        // A dev reload advertises the same version as the installed bundle,
        // including when only the not-found page needs the newer schema.
        #[derive(serde::Deserialize)]
        struct Header { v: u32 }
        let version = self.manifest.screens.iter().map(|s| s.document)
            .chain(self.manifest.native_not_found)
            .filter_map(|doc| serde_json::from_str::<Header>(doc).ok())
            .map(|header| header.v).max().unwrap_or(1);
        format!("{{\"v\":{version},\"screens\":[{}],\"not_found\":{}}}\n", screens.join(","), self.manifest.native_not_found.unwrap_or("null"))
    }

    /// Replaces the in-memory session store. [`SessionStore::persistent`](crate::SessionStore::persistent)
    /// keeps sessions across a process restart. Under `perk dev` the dev
    /// session file stays in charge, so a rebuild does not sign visitors out.
    /// The primary session cookie: its name, domain and lifetime.
    /// [`RequestContext::login`](crate::RequestContext::login) sets this one.
    pub fn session_cookie(mut self, policy: CookiePolicy) -> Self {
        if self.cookies.is_empty() {
            self.cookies.push(policy);
        } else {
            self.cookies[0] = policy;
        }
        self.set_by_code.cookies = true;
        self
    }

    /// Another session cookie, for a staff or ads session that must not share
    /// `perk_session`. Read it with [`RequestContext::user_cookie`](crate::RequestContext::user_cookie).
    pub fn add_session_cookie(mut self, policy: CookiePolicy) -> Self {
        if self.cookies.is_empty() {
            self.cookies.push(CookiePolicy::default());
        }
        self.cookies.push(policy);
        self.set_by_code.cookies = true;
        self
    }

    /// Answers only when the `Host` header (port stripped) equals `host`.
    /// [`by_host`] picks among apps that set this.
    pub fn host_name(mut self, host: impl Into<String>) -> Self {
        self.hosts.push(normalize_host(&host.into()));
        self
    }

    pub fn session_store(mut self, store: SessionStore) -> Self {
        if crate::dev::session_file().is_none() {
            self.sessions = store;
        }
        self.set_by_code.sessions = true;
        self
    }

    /// Registers a form action. The framework checks the request's origin and
    /// CSRF token before the action runs.
    pub fn action<F, Fut, R>(mut self, path: &str, f: F) -> Self
    where
        F: Fn(RequestContext<S>, Form) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = R> + Send + 'static,
        R: ActionReply,
    {
        #[cfg(debug_assertions)]
        let action_name = {
            crate::data::test_event("registered", path);
            path.to_owned()
        };
        self.actions.push((path.to_owned(), Arc::new(move |ctx, form| {
            #[cfg(debug_assertions)]
            crate::data::test_event("actions", &action_name);
            let fut = f(ctx, form);
            Box::pin(async move { fut.await.into_reply() })
        })));
        self
    }

    /// A WebSocket. The session comes from the cookie or `Authorization: Bearer`.
    /// [`RequestContext::logout_user`](crate::RequestContext::logout_user) ends
    /// the socket for that user; read it with [`crate::LiveSocket::recv`].
    pub fn websocket<F, Fut>(mut self, path: &str, f: F) -> Self
    where
        F: Fn(crate::LiveSocket, RequestContext<S>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.sockets.push((path.to_owned(), Arc::new(move |live, ctx| Box::pin(f(live, ctx)))));
        self
    }

    /// A JSON write that is not a form. The body is a JSON value. The response
    /// is JSON. Same-origin rules match a form action; there is no CSRF field
    /// because a cross-site page cannot POST `application/json` without a preflight.
    pub fn command<F, Fut>(mut self, path: &str, f: F) -> Self
    where
        F: Fn(RequestContext<S>, serde_json::Value) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<serde_json::Value, Error>> + Send + 'static,
    {
        self.commands.push((path.to_owned(), Arc::new(move |ctx, body| Box::pin(f(ctx, body)))));
        self
    }

    /// A multipart write that returns JSON, like a [`command`](App::command).
    /// `$upload` posts a staged file here. The body uses the same
    /// [`upload_limit`](App::upload_limit) as form actions.
    pub fn upload_command<F, Fut>(mut self, path: &str, f: F) -> Self
    where
        F: Fn(RequestContext<S>, Form) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<serde_json::Value, Error>> + Send + 'static,
    {
        self.upload_commands.push((path.to_owned(), Arc::new(move |ctx, form| Box::pin(f(ctx, form)))));
        self
    }

    /// Receive a native streaming multipart request. Read each field with
    /// `chunk()`, authorise before storing bytes and commit only after EOF.
    /// The configured upload limit covers the entire multipart body.
    pub fn stream_upload<F, Fut>(mut self, path: &str, f: F) -> Self
    where
        F: Fn(RequestContext<S>, axum::extract::Multipart) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        self.stream_uploads.push((path.to_owned(), Arc::new(move |ctx, body| Box::pin(f(ctx, body)))));
        self
    }

    /// Serve a signed-in user's UTF-8 document with strong validators and
    /// resumable byte ranges. Authorise access inside the callback on every
    /// request. The callback materialises the entire document for each range.
    pub fn download<F, Fut>(mut self, path: &str, f: F) -> Self
    where
        F: Fn(RequestContext<S>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String, Error>> + Send + 'static,
    {
        self.downloads.push((path.to_owned(), Arc::new(move |ctx,_| {
            let result = f(ctx);
            Box::pin(async move { result.await.map(|s| (s.into_bytes(),false)) })
        })));
        self
    }

    /// Serve authenticated bytes with the same ETag and range semantics as download.
    /// The app must authorize the requested path within the current account.
    pub fn download_bytes<F, Fut>(mut self, path: &str, f: F) -> Self
    where
        F: Fn(RequestContext<S>,String) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Vec<u8>, Error>> + Send + 'static,
    {
        self.downloads.push((path.to_owned(), Arc::new(move |ctx,path| {
            let result = f(ctx,path);
            Box::pin(async move { result.await.map(|b| (b,true)) })
        })));
        self
    }

    /// Register an authenticated store verification command. Only return
    /// Ok(()) after checking evidence with the store, binding it to the user
    /// and durably granting access. Restores and retries must be idempotent.
    pub fn purchase<F, Fut>(self, path: &str, verify: F) -> Self
    where
        F: Fn(RequestContext<S>, crate::PurchaseEvidence) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        let verify = Arc::new(verify);
        self.command(path, move |ctx, body| {
            let verify = verify.clone();
            async move {
                ctx.require_user()?;
                verify(ctx, crate::PurchaseEvidence::parse(body)?).await?;
                Ok(serde_json::json!({"granted": true}))
            }
        })
    }

    pub fn routes(&self) -> &[Route<S>] {
        &self.manifest.routes
    }

    /// A handle on the application state, e.g. for tests or background tasks.
    pub fn state(&self) -> Arc<S> {
        self.state.clone()
    }

    /// Lists the pages of a prerendered dynamic route. `P` is the route's
    /// generated `Params`, such as `generated::page_docs__slug_::Params`;
    /// the function gets the application state.
    ///
    /// ```ignore
    /// use generated::page_docs__slug_::Params;
    /// app.entries(|state: Arc<AppState>| async move {
    ///     Ok(state.docs.iter().map(|d| Params { slug: d.slug.clone() }).collect())
    /// })
    /// ```
    ///
    /// Pages that other prerendered pages link to are found without being
    /// listed; listing them all is still the safer habit.
    pub fn entries<P, F, Fut>(mut self, f: F) -> Self
    where
        P: RouteParams,
        F: Fn(Arc<S>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Vec<P>, Error>> + Send + 'static,
    {
        let f = Arc::new(f);
        self.entries.push((
            P::PATTERN,
            Arc::new(move |state| {
                let f = f.clone();
                Box::pin(async move { Ok(f(state).await?.iter().map(RouteParams::pairs).collect()) })
            }),
        ));
        self
    }

    /// A route that returns a file rather than a page, rendered on every
    /// request, such as a feed that changes between deploys.
    /// [`App::prerendered_file`] renders it once instead.
    pub fn file<F, Fut, B>(self, path: &str, content_type: &str, f: F) -> Self
    where
        F: Fn(FileContext<S>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<B, Error>> + Send + 'static,
        B: Into<Vec<u8>>,
    {
        self.add_file(path, content_type, false, f)
    }

    /// A file route rendered once, like a prerendered page: written by
    /// [`App::build`] and served from memory. Typical for `sitemap.xml`,
    /// `robots.txt` or a search index.
    ///
    /// ```ignore
    /// app.prerendered_file("/sitemap.xml", "application/xml", |f| async move {
    ///     Ok(sitemap(f.pages()))
    /// })
    /// ```
    pub fn prerendered_file<F, Fut, B>(self, path: &str, content_type: &str, f: F) -> Self
    where
        F: Fn(FileContext<S>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<B, Error>> + Send + 'static,
        B: Into<Vec<u8>>,
    {
        self.add_file(path, content_type, true, f)
    }

    fn add_file<F, Fut, B>(mut self, path: &str, content_type: &str, prerender: bool, f: F) -> Self
    where
        F: Fn(FileContext<S>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<B, Error>> + Send + 'static,
        B: Into<Vec<u8>>,
    {
        let f = Arc::new(f);
        self.files.push(FileRoute {
            path: path.to_owned(),
            content_type: content_type.to_owned(),
            prerender,
            f: Arc::new(move |ctx| {
                let f = f.clone();
                Box::pin(async move { f(ctx).await.map(Into::into) })
            }),
        });
        self
    }

    /// The `[build] base` [`App::build`] uses. `""` writes a relative URL for
    /// every root path, so the same directory works at `/` and under a
    /// repository name. `"/docs"` prefixes them. `perk serve` is unchanged.
    ///
    /// A route is still written from the site root (`/guide`). The base is
    /// not part of that path; don't give a route the base as its prefix.
    pub fn base(mut self, base: impl Into<String>) -> Self {
        self.base = Some(base.into());
        self.set_by_code.base = true;
        self
    }

    /// Lets [`App::build`] finish when a prerendered page links to nothing
    /// or to a missing anchor. The links are reported either way.
    pub fn allow_broken_links(mut self, on: bool) -> Self {
        self.allow_broken_links = on;
        self
    }

    fn site_base(&self) -> Result<crate::site::Base, Error> {
        crate::site::Base::parse(self.base.as_deref()).map_err(Error::Internal)
    }

    /// Paths a link may point at that are not pages: assets, public files,
    /// file routes and data endpoints.
    fn known_files(&self) -> std::collections::BTreeSet<String> {
        let mut known: std::collections::BTreeSet<String> = self.manifest.assets.iter().map(|a| a.path.to_owned()).collect();
        known.extend(self.manifest.public.iter().map(|p| p.path.to_owned()));
        known.extend(self.files.iter().map(|f| f.path.clone()));
        known.insert("/404.html".into());
        known
    }

    /// Renders every prerendered page, its `__data.json`, every prerendered
    /// file route and `404.perk`, with a context that has no request.
    ///
    /// Dynamic routes are rendered for their [`entries`](App::entries) and
    /// for any URL a prerendered page links to. Fails if a page fails to
    /// render, a listed entry is not found, or a prerendered dynamic route
    /// ends up with no pages. Broken links are returned, not failed on.
    pub async fn prerender(&self) -> Result<Prerendered, Error> {
        self.guards.validate(&self.manifest)?;
        let routes = &self.manifest.routes;
        let mut errors = Vec::new();
        let mut seeds = Vec::new();
        for r in routes.iter().filter(|r| r.prerender && r.params.is_empty()) {
            seeds.push((r.path.to_owned(), None));
        }
        for (pattern, f) in &self.entries {
            match routes.iter().find(|r| r.path == *pattern) {
                None => errors.push(format!("entries for {pattern}: no such route")),
                Some(r) if !r.prerender => errors.push(format!("entries for {pattern}: the page is not prerendered; add `export const prerender = true` to it or its layout")),
                Some(r) => match f(self.state.clone()).await {
                    Ok(list) => {
                        for params in list {
                            match crate::site::entry_url(pattern, r.optional, &params) {
                                Ok(url) => seeds.push((url, Some(crate::site::ENTRY.to_owned()))),
                                Err(e) => errors.push(format!("entries for {e}")),
                            }
                        }
                    }
                    Err(e) => errors.push(format!("entries for {pattern}: {e}")),
                },
            }
        }
        let known = self.known_files();
        let base = self.site_base()?;
        let state = self.state.clone();
        let renders: Vec<RenderFn<S>> = routes.iter().map(|r| r.render).collect();
        let crawl = crate::site::crawl(routes, seeds, crate::site::Known { files: &known, base }, move |i, input| {
            let ctx = RequestContext::for_build(state.clone());
            let render = renders[i];
            Box::pin(async move { render(&ctx, &input).await.map(|p| p.html) })
        })
        .await;
        errors.extend(crawl.errors);

        let mut data = Vec::new();
        // A static site has no browser code that fetches page data.
        let pages_with_data = if self.manifest.static_output { &crawl.pages[..0] } else { &crawl.pages[..] };
        for p in pages_with_data {
            let Some(d) = routes[p.route].data else { continue };
            let ctx = RequestContext::for_build(self.state.clone());
            let input = RouteInput { params: p.params.clone(), query: Vec::new() };
            match d(&ctx, &input).await {
                Ok(v) => data.push((data_path(&p.url), v.value.to_string())),
                Err(e) => errors.push(format!("{}: {e}", data_path(&p.url))),
            }
        }
        let urls: Arc<Vec<String>> = Arc::new(crawl.pages.iter().map(|p| p.url.clone()).collect());
        let mut files = Vec::new();
        for f in self.files.iter().filter(|f| f.prerender) {
            let fc = FileContext { ctx: RequestContext::for_build(self.state.clone()), pages: urls.clone() };
            match (f.f)(fc).await {
                Ok(body) => files.push((f.path.clone(), f.content_type.clone(), body)),
                Err(e) => errors.push(format!("{}: {e}", f.path)),
            }
        }
        let not_found = match self.manifest.not_found {
            None => None,
            Some(render) => {
                let ctx = RequestContext::for_build(self.state.clone());
                match render(&ctx, &RouteInput::default()).await {
                    Ok(p) => Some(p.html),
                    Err(e) => {
                        errors.push(format!("404.perk: {e}"));
                        None
                    }
                }
            }
        };
        if !errors.is_empty() {
            return Err(Error::Internal(format!("prerendering failed:\n  {}", errors.join("\n  "))));
        }
        Ok(Prerendered { pages: crawl.pages.into_iter().map(|p| (p.url, p.html)).collect(), data, files, not_found, broken_links: crawl.broken })
    }

    /// What `[build] output = "static"` cannot have: anything that needs a
    /// server once the site is built.
    fn static_problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.manifest.static_output {
            return out;
        }
        for (path, _) in &self.manifest.endpoints {
            out.push(format!("endpoint {path} requires a running server"));
        }
        for path in self.actions.iter().map(|a| &a.0).chain(self.stream_uploads.iter().map(|a| &a.0)).chain(self.upload_commands.iter().map(|a| &a.0)) {
            out.push(format!("form action {path}: a static site has no server to post to"));
        }
        for f in self.files.iter().filter(|f| !f.prerender) {
            out.push(format!("file route {}: use `prerendered_file` in a static site", f.path));
        }
        for r in self.manifest.routes.iter().filter(|r| !r.prerender) {
            out.push(format!("{}: not prerendered", r.path));
        }
        out
    }

    /// Writes prerendered pages, their data, file routes, `404.html`,
    /// `public/` and every asset to `dir`.
    ///
    /// Fails on anything [`App::prerender`] fails on, and on a broken link
    /// unless [`App::allow_broken_links`] is on. With
    /// `[build] output = "static"`, it also fails if the app has a form
    /// action or a file route rendered per request.
    ///
    /// `[build] base` (or [`App::base`]) rewrites root paths in the HTML it
    /// writes. `"/docs"` prefixes them; `""` makes each one relative to its
    /// page. Paths on disk stay where they are (`_perk/assets/…`). `perk serve`
    /// still emits root paths.
    pub async fn build(&self, dir: &Path) -> std::io::Result<BuildReport> {
        let problems = self.static_problems();
        if !problems.is_empty() {
            return Err(std::io::Error::other(format!("a static build cannot have:\n  {}", problems.join("\n  "))));
        }
        let base = self.site_base().map_err(std::io::Error::other)?;
        let site = self.prerender().await.map_err(std::io::Error::other)?;
        if !site.broken_links.is_empty() {
            if !self.allow_broken_links {
                return Err(std::io::Error::other(format!("{} broken link(s):\n  {}", site.broken_links.len(), site.broken_links.join("\n  "))));
            }
            for b in &site.broken_links {
                eprintln!("warning: {b}");
            }
        }
        let mut files = Vec::new();
        let mut write = |rel: String, body: &[u8]| -> std::io::Result<()> {
            let file = dir.join(&rel);
            std::fs::create_dir_all(file.parent().unwrap())?;
            std::fs::write(&file, body)?;
            files.push(rel);
            Ok(())
        };
        for (url, html) in &site.pages {
            let html = crate::site::apply_base(html, url, &base);
            write(crate::site::page_file(url), html.as_bytes())?;
        }
        for (url, json) in &site.data {
            write(crate::site::percent_decode(url.trim_start_matches('/')), json.as_bytes())?;
        }
        for (path, _, body) in &site.files {
            write(path.trim_start_matches('/').to_owned(), body)?;
        }
        if let Some(html) = &site.not_found {
            // A host that serves 404.html at the missing URL resolves
            // relative links from that URL. A prefix stays correct; an
            // empty base is written as if the file lived at `/`.
            let html = crate::site::apply_base(html, "/", &base);
            write("404.html".into(), html.as_bytes())?;
        }
        for p in &self.manifest.public {
            write(p.path.trim_start_matches('/').to_owned(), p.body)?;
        }
        for a in &self.manifest.assets {
            write(a.path.trim_start_matches('/').to_owned(), a.body.as_bytes())?;
        }
        Ok(BuildReport { files, broken_links: site.broken_links })
    }

    /// Builds the router. Prerendered pages and files are rendered once,
    /// here; a broken link between them is printed as a warning.
    pub async fn into_router(mut self) -> Result<Router, Error> {
        let site = self.prerender().await?;
        for b in &site.broken_links {
            eprintln!("perk: warning: {b}");
        }
        let native_screens = self.native_screens();
        let gate = self.native_min_version.take().map(|min| Arc::new(NativeGate::new(min, self.native_name.as_deref())));
        let pages: HashMap<String, String> = site.pages.into_iter().collect();
        let page_data: HashMap<String, String> = site.data.into_iter().collect();
        let pages = Arc::new(pages);
        let page_data = Arc::new(page_data);
        let route_table = Arc::new(std::mem::take(&mut self.manifest.routes));
        let shared = Arc::new(Shared {
            guards: self.guards,
            extensions: self.extensions,
            state: self.state,
            sessions: self.sessions,
            secure_cookies: self.secure_cookies,
            login_path: self.login_path,
            cookies: if self.cookies.is_empty() { vec![CookiePolicy::default()] } else { self.cookies },
            routes: route_table.clone(),
            not_found: site.not_found,
            error_page: self.manifest.error_page,
            hub: self.hub.clone(),
            upload_limit: self.upload_limit,
        });
        let mut router = Router::new();

        for (path, methods) in self.manifest.endpoints {
            let taken = self.actions.iter().map(|a| &a.0)
                .chain(self.commands.iter().map(|a| &a.0)).chain(self.upload_commands.iter().map(|a| &a.0)).chain(self.stream_uploads.iter().map(|a| &a.0))
                .chain(self.downloads.iter().map(|a| &a.0))
                .chain(self.sockets.iter().map(|a| &a.0))
                .chain(self.files.iter().map(|f| &f.path));
            if taken.into_iter().any(|url| url == path) {
                return Err(Error::Internal(format!("endpoint {path} conflicts with a registered handler")));
            }
            router = router.route(path, methods.with_state(shared.state.clone()));
        }

        // Axum cannot register competing /{id=int} and /{slug} routes,
        // or a data suffix after a rest segment. Select page patterns in
        // one place, using the same matcher as the prerender crawler.
        let web = Arc::new(PageRouter {
            shared: shared.clone(),
            fixed: route_table.iter().enumerate().filter(|(_, r)| r.params.is_empty())
                .map(|(i,r)| (r.path, i)).collect(),
            native: self.manifest.native_data,
            screens: self.manifest.screens,
            pages: pages.clone(),
            page_data,
        });
        let serve = move |request: axum::extract::Request| {
            let web = web.clone();
            async move {
                let (parts, _) = request.into_parts();
                web.visit(&parts).await
            }
        };
        // A registered POST at the same URL would bypass the GET fallback.
        for path in self.actions.iter().map(|a| &a.0).chain(self.commands.iter().map(|a| &a.0)).chain(self.upload_commands.iter().map(|a| &a.0)).chain(self.stream_uploads.iter().map(|a| &a.0)) {
            if crate::site::match_route(&route_table, path).is_some() {
                router = router.route(path, get(serve.clone()));
            }
        }

        for (path, socket) in self.sockets {
            let shared = shared.clone();
            router = router.route(
                &path,
                get(move |ws: axum::extract::ws::WebSocketUpgrade, request: axum::extract::Request| {
                    let socket = socket.clone();
                    let shared = shared.clone();
                    async move {
                        let ctx = shared.context(request.headers(), shared.extensions.capture(request.extensions()));
                        let user = ctx.user().map(|u| u.id);
                        let hub = shared.hub.clone();
                        ws.on_upgrade(move |stream| async move {
                            let close = match &user {
                                Some(id) => hub.arm(id),
                                None => tokio::sync::watch::channel(false).1,
                            };
                            socket(crate::LiveSocket::new(stream, close), ctx).await;
                        })
                    }
                }),
            );
        }

        for (path, download) in self.downloads {
            let shared = shared.clone();
            router = router.route(&path, get(move |request: axum::extract::Request| {
                let download = download.clone();
                let shared = shared.clone();
                async move {
                    let ctx = shared.context(request.headers(), shared.extensions.capture(request.extensions()));
                    if let Err(e) = ctx.require_user() { return json_error(&e); }
                    match download(ctx,request.uri().path().to_owned()).await {
                        Ok((bytes,binary)) => crate::mobile::download_response(bytes,binary, request.headers()),
                        Err(e) => json_error(&e),
                    }
                }
            }));
        }

        for (path, upload) in self.stream_uploads {
            let shared = shared.clone();
            router = router.route(&path, post(move |mut request: axum::extract::Request| {
                let upload = upload.clone();
                let shared = shared.clone();
                async move {
                    if !is_native_client(request.headers()) || !same_origin(request.headers()) {
                        return json_error(&Error::Forbidden);
                    }
                    request.headers_mut().remove(header::COOKIE);
                    let ctx = shared.context(request.headers(), shared.extensions.capture(request.extensions()));
                    // The multipart parser drains every immediately ready frame before
                    // returning a chunk. Bound each poll even with a fast in-memory body.
                    use futures_util::{StreamExt, stream};
                    let request = request.map(|body| {
                        let frames = body.into_data_stream().flat_map(|frame| {
                            let mut frame = Some(frame);
                            stream::poll_fn(move |_| {
                                let part = match frame.as_mut() {
                                    Some(Ok(bytes)) if bytes.len() > 65536 => Some(Ok(bytes.split_to(65536))),
                                    _ => frame.take(),
                                };
                                std::task::Poll::Ready(part)
                            })
                        });
                        Body::from_stream(frames.then(|frame| async move {
                            tokio::task::yield_now().await;
                            frame
                        }))
                    });
                    let multipart = match axum::extract::Multipart::from_request(request, &()).await {
                        Ok(multipart) => multipart,
                        Err(_) => return json_error(&Error::BadRequest("expected multipart upload".into())),
                    };
                    match upload(ctx, multipart).await {
                        Ok(()) => Response::builder().header(header::CONTENT_TYPE, "application/json")
                            .header(header::CACHE_CONTROL, "no-store").body(Body::from(r#"{"uploaded":true}"#)).unwrap(),
                        Err(e) => json_error(&e),
                    }
                }
            }));
        }

        for (path, upload) in self.upload_commands {
            let shared = shared.clone();
            router = router.route(
                &path,
                post(move |headers: HeaderMap, request: axum::extract::Request| {
                    let upload = upload.clone();
                    let shared = shared.clone();
                    async move {
                        let extensions = shared.extensions.capture(request.extensions());
                        if !is_native_client(&headers) || !same_origin(&headers) {
                            return json_error(&Error::Forbidden);
                        }
                        let (fields, files) = match read_submission(request, shared.upload_limit).await {
                            Ok(body) => body,
                            Err(e) => return json_error(&e),
                        };
                        let ctx = shared.context(&headers, extensions);
                        match upload(ctx, Form { fields, files }).await {
                            Ok(v) => {
                                let body = v.to_string();
                                Response::builder().header(header::CONTENT_TYPE, "application/json").header(header::CACHE_CONTROL, "no-store").body(Body::from(body)).unwrap()
                            }
                            Err(e) => json_error(&e),
                        }
                    }
                }),
            );
        }

        for (path, command) in self.commands {
            let shared = shared.clone();
            router = router.route(
                &path,
                post(move |headers: HeaderMap, request: axum::extract::Request| {
                    let command = command.clone();
                    let shared = shared.clone();
                    async move {
                        let extensions = shared.extensions.capture(request.extensions());
                        if !same_origin(&headers) {
                            return shared.error(&Error::Forbidden, Some(&shared.context(&headers, extensions))).await;
                        }
                        // JSON commands rely on the non-simple content type for browser POSTs.
                        let content_type = headers.get(header::CONTENT_TYPE)
                            .and_then(|v| v.to_str().ok()).unwrap_or("").split(';').next().unwrap_or("");
                        if !content_type.trim().eq_ignore_ascii_case("application/json") {
                            return json_error(&Error::BadRequest("expected application/json".into()));
                        }
                        let bytes = match axum::body::to_bytes(request.into_body(), 1024 * 1024).await {
                            Ok(b) => b,
                            Err(_) => return shared.error(&Error::BadRequest("the body is too large".into()), Some(&shared.context(&headers, extensions))).await,
                        };
                        let value = if bytes.is_empty() {
                            serde_json::Value::Null
                        } else {
                            match serde_json::from_slice(&bytes) {
                                Ok(v) => v,
                                Err(_) => return shared.error(&Error::BadRequest("expected JSON".into()), Some(&shared.context(&headers, extensions))).await,
                            }
                        };
                        let ctx = shared.context(&headers, extensions);
                        match command(ctx, value).await {
                            Ok(v) => {
                                let body = v.to_string();
                                Response::builder().header(header::CONTENT_TYPE, "application/json").header(header::CACHE_CONTROL, "no-store").body(Body::from(body)).unwrap()
                            }
                            Err(e) => json_error(&e),
                        }
                    }
                }),
            );
        }

        for (path, action) in self.actions {
            let shared = shared.clone();
            router = router.route(
                &path,
                post(move |headers: HeaderMap, request: axum::extract::Request| {
                    let action = action.clone();
                    let shared = shared.clone();
                    async move {
                        // The phone names itself with `Perk-Client: native` and
                        // authenticates with a bearer token. The token is not
                        // attached to cross-site requests the way a cookie is,
                        // so the form's origin check and CSRF token do not apply.
                        // A browser form is unchanged: 303, cookie, CSRF.
                        let extensions = shared.extensions.capture(request.extensions());
                        let native = is_native_client(&headers);
                        let enhanced = headers.get("perk-client").is_some_and(|h| h.as_bytes().eq_ignore_ascii_case(b"enhanced"));
                        let reject = |e| enhanced::respond(Err(e), HashMap::new(), &shared.login_path, Vec::new());
                        if !native && !same_origin(&headers) {
                            if enhanced { return reject(Error::Forbidden); }
                            return shared.error(&Error::Forbidden, Some(&shared.context(&headers, extensions))).await;
                        }
                        let (fields, files) = match read_submission(request, shared.upload_limit).await {
                            Ok(body) => body,
                            Err(e) if native => return json_error(&e),
                            Err(e) if enhanced => return reject(e),
                            Err(e) => return shared.error(&e, Some(&shared.context(&headers, extensions))).await,
                        };
                        let save = native && headers.get("perk-save").is_some_and(|h| h == "1");
                        let ctx = if save {
                            // Never replay a device write under a browser cookie.
                            let mut device = headers.clone();
                            device.remove(header::COOKIE);
                            shared.context(&device, extensions)
                        } else {
                            shared.context(&headers, extensions)
                        };
                        if !native && !ctx.check_csrf(fields.get("_csrf").map(String::as_str)) {
                            if enhanced && ctx.session_id().is_none() { return reject(Error::Unauthorized); }
                            let error = Error::BadRequest("This form has expired. Reload the page and try again.".into());
                            if enhanced { return reject(error); }
                            return shared.error(&error, Some(&ctx)).await;
                        }
                        let form = Form { fields: fields.clone(), files };
                        let result = action(ctx.clone(), form).await;
                        if save {
                            // A queued write cannot change the active identity or navigate.
                            if !ctx.take_set_cookies().is_empty() || matches!(result, Ok(Outcome::Redirect(_))) {
                                return json_error(&Error::BadRequest("A background save must preserve the session and return success.".into()));
                            }
                            return enhanced::respond(result, fields, &shared.login_path, Vec::new());
                        }
                        if enhanced {
                            return enhanced::respond(result, fields, &shared.login_path, ctx.take_set_cookies());
                        }
                        match result {
                            Ok(Outcome::Redirect(Redirect(to)) | Outcome::Success(Redirect(to))) => {
                                if native { native_result(&to, ctx.session_id(), ctx.take_set_cookies()) }
                                else { redirect(&to, ctx.take_set_cookies()) }
                            }
                            Ok(Outcome::Invalid(invalid)) if native => invalid_json(&invalid, &fields),
                            Ok(Outcome::Invalid(invalid)) => shared.rerender(&headers, &ctx, &fields, &invalid).await,
                            Err(e) if native => json_error(&e),
                            Err(Error::Unauthorized) => redirect(&shared.login_path, ctx.take_set_cookies()),
                            Err(e) => shared.error(&e, Some(&ctx)).await,
                        }
                    }
                }),
            );
        }

        let built_files: HashMap<String, (String, Vec<u8>)> = site.files.into_iter().map(|(p, ct, b)| (p, (ct, b))).collect();
        let page_urls: Arc<Vec<String>> = Arc::new(pages.keys().cloned().collect::<std::collections::BTreeSet<_>>().into_iter().collect());
        for f in self.files {
            if let Some((ct, body)) = built_files.get(&f.path) {
                let (ct, body) = (ct.clone(), body.clone());
                router = router.route(
                    &f.path,
                    get(move || async move {
                        Response::builder()
                            .header(header::CONTENT_TYPE, ct)
                            .header(header::CACHE_CONTROL, if crate::dev::enabled() { "no-cache" } else { "public, max-age=300" })
                            .body(Body::from(body))
                            .unwrap()
                    }),
                );
                continue;
            }
            let shared = shared.clone();
            let page_urls = page_urls.clone();
            let (ct, func) = (f.content_type.clone(), f.f.clone());
            router = router.route(
                &f.path,
                get(move |request: axum::extract::Request| async move {
                    let ctx = shared.context(request.headers(), shared.extensions.capture(request.extensions()));
                    match func(FileContext { ctx: ctx.clone(), pages: page_urls }).await {
                        Ok(body) => {
                            let mut res = Response::builder().header(header::CONTENT_TYPE, ct);
                            res = cache_headers(res, ctx.is_personalised());
                            res = apply_cookies(res, ctx.take_set_cookies());
                            res.body(Body::from(body)).unwrap()
                        }
                        Err(e) => shared.error(&e, Some(&ctx)).await,
                    }
                }),
            );
        }

        for asset in self.manifest.assets {
            router = router.route(
                asset.path,
                get(move || async move {
                    Response::builder()
                        .header(header::CONTENT_TYPE, asset.content_type)
                        .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
                        .body(Body::from(asset.body))
                        .unwrap()
                }),
            );
        }

        for file in self.manifest.public {
            router = router.route(
                file.path,
                get(move |headers: HeaderMap| async move {
                    let etag = format!("\"{}\"", file.etag);
                    let res = Response::builder()
                        .header(header::CONTENT_TYPE, file.content_type)
                        .header(header::CACHE_CONTROL, if crate::dev::enabled() || matches!(file.path, "/perk-sw.js" | "/_perk/asset-manifest.json") { "no-cache" }
                            else if file.path.starts_with("/_perk/assets/") { "public, max-age=31536000, immutable" }
                            else { "public, max-age=3600" })
                        .header(header::ETAG, &etag);
                    if headers.get(header::IF_NONE_MATCH).is_some_and(|v| v.as_bytes() == etag.as_bytes()) {
                        return res.status(StatusCode::NOT_MODIFIED).body(Body::empty()).unwrap();
                    }
                    res.body(Body::from(file.body)).unwrap()
                }),
            );
        }

        router = router.layer(axum::extract::DefaultBodyLimit::max(self.upload_limit));
        router = router.fallback(get(serve));
        // An app older than `[native] min_version` is turned away before
        // anything else looks at its request.
        if let Some(gate) = gate {
            router = router.layer(axum::middleware::from_fn(move |request: axum::extract::Request, next: axum::middleware::Next| {
                let gate = gate.clone();
                async move {
                    match gate.refuse(&request) {
                        Some(response) => response,
                        None => next.run(request).await,
                    }
                }
            }));
        }
        // The dev routes come last, so the gate does not cover them: a
        // debug app always gets its screens.
        if crate::dev::enabled() {
            router = crate::dev::install(router, native_screens);
        }
        Ok(router)
    }
}

/// Turns away phone apps older than `[native] min_version`.
struct NativeGate {
    min: [u64; 3],
    body: String,
}

impl NativeGate {
    fn new(min_version: String, name: Option<&str>) -> Self {
        let min = crate::config::parse_version(&min_version).unwrap_or_else(|| panic!("error: perk.toml: [native] min_version is {min_version:?}, and should be one to three numbers joined by dots"));
        let error = match name {
            Some(name) => format!("Update {name} to keep using it."),
            None => "This version of the app is no longer supported. Update it to continue.".to_owned(),
        };
        Self { min, body: serde_json::json!({ "error": error, "min_version": min_version }).to_string() }
    }

    /// `426` for a request from a phone app that is too old, and `None`
    /// for every other request.
    ///
    /// The app sends its version as `Perk-App-Version`. One that sends
    /// none, or one that is not a version, is older than any minimum.
    fn refuse(&self, request: &axum::extract::Request) -> Option<Response<Body>> {
        let headers = request.headers();
        let asks_as_native = request.uri().query().is_some_and(|q| query_pairs(q).iter().any(|(k, v)| k == crate::data::defaults::CLIENT && v == "native"));
        if !is_native_client(headers) && !asks_as_native {
            return None;
        }
        let version = headers.get("perk-app-version").and_then(|v| v.to_str().ok()).and_then(|v| crate::config::parse_version(v.trim()));
        if version.is_some_and(|v| v >= self.min) {
            return None;
        }
        Some(
            Response::builder()
                .status(StatusCode::UPGRADE_REQUIRED)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::CACHE_CONTROL, "no-store")
                .body(Body::from(self.body.clone()))
                .unwrap(),
        )
    }
}

fn static_html(html: String) -> Response<Body> {
    Response::builder()
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        // In development a reload must show the new build.
        .header(header::CACHE_CONTROL, if crate::dev::enabled() { "no-cache" } else { "public, max-age=300" })
        .body(Body::from(html))
        .unwrap()
}

/// `GET {route}/__data.json`. `?__client=web` (the default) uses the web
/// view's projection. `?__client=native` uses the phone screen's. A static
/// file is only the web view's data.
async fn data_endpoint<S>(ctx: &RequestContext<S>, data: DataFn<S>, input: &RouteInput) -> Response<Body> {
    let t0 = std::time::Instant::now();
    match data(ctx, input).await {
        Ok(d) => {
            let body = d.value.to_string();
            let timing = format!("sources;dur={:.3}, render;dur={:.3}", d.sources_time.as_secs_f64() * 1000.0, t0.elapsed().saturating_sub(d.sources_time).as_secs_f64() * 1000.0);
            let mut res = Response::builder().header(header::CONTENT_TYPE, "application/json").header("server-timing", timing);
            // Page data exists to serve a session, so it is never stored by a shared cache.
            res = cache_headers(res, true);
            res = apply_cookies(res, ctx.take_set_cookies());
            res.body(Body::from(body)).unwrap()
        }
        Err(e) => json_error(&e),
    }
}

fn static_json(json: String) -> Response<Body> {
    Response::builder()
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, if crate::dev::enabled() { "no-cache" } else { crate::data::defaults::STATIC_CACHE })
        .body(Body::from(json))
        .unwrap()
}

/// `/blog/{slug}` → `/blog/{slug}/__data.json`; `/` → `/__data.json`.
pub fn data_path(route: &str) -> String {
    format!("{}/{}", route.trim_end_matches('/'), crate::data::defaults::DATA_FILE)
}

#[path = "page_router.rs"]
mod page_router;
use page_router::PageRouter;

fn html_error<S>(page: Page, ctx: &RequestContext<S>, e: &Error) -> Response<Body> {
    let status = StatusCode::from_u16(e.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let mut res = html_response(page, ctx);
    *res.status_mut() = status;
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

fn html_response<S>(page: Page, ctx: &RequestContext<S>) -> Response<Body> {
    let timing = format!("sources;dur={:.3}, render;dur={:.3}", page.sources_time.as_secs_f64() * 1000.0, page.render_time.as_secs_f64() * 1000.0);
    let mut res = Response::builder().header(header::CONTENT_TYPE, "text/html; charset=utf-8").header("server-timing", timing);
    // A deferred read might use the session after headers have gone out.
    res = cache_headers(res, page.stream.is_some() || ctx.is_personalised());
    let body = match page.stream {
        Some(stream) => {
            // Proxies that understand this hint can forward the shell immediately.
            res = res.header("x-accel-buffering", "no");
            Body::from_stream(stream)
        }
        None => Body::from(page.html),
    };
    apply_cookies(res, ctx.take_set_cookies()).body(body).unwrap()
}

fn query_pairs(q: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for pair in q.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        out.push((percent_decode(k), percent_decode(v)));
    }
    out
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < b.len() => {
                let hex = &s[i + 1..i + 3];
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                } else {
                    out.push(b[i]);
                    i += 1;
                }
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn apply_cookies(mut res: axum::http::response::Builder, cookies: Vec<String>) -> axum::http::response::Builder {
    for c in cookies {
        res = res.header(header::SET_COOKIE, c);
    }
    res
}

fn cache_headers(res: axum::http::response::Builder, personalised: bool) -> axum::http::response::Builder {
    if personalised {
        res.header(header::CACHE_CONTROL, "private, no-store").header(header::VARY, "Cookie")
    } else {
        res.header(header::CACHE_CONTROL, "no-cache")
    }
}

/// Accepts requests whose `Origin` (when sent) matches the `Host` they were sent to.
fn same_origin(headers: &HeaderMap) -> bool {
    if headers.get("sec-fetch-site").is_some_and(|v| v == "cross-site") {
        return false;
    }
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return true;
    };
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
    origin == format!("http://{host}") || origin == format!("https://{host}")
}

/// `Perk-Client: native`. The phone posts the same form body as the browser
/// and gets `{redirect, token}` instead of a 303.
fn is_native_client(headers: &HeaderMap) -> bool {
    headers.get("perk-client").and_then(|v| v.to_str().ok()).is_some_and(|v| v.eq_ignore_ascii_case("native"))
}

fn native_installation(headers: &HeaderMap) -> Option<Arc<str>> {
    if !is_native_client(headers) { return None; }
    let mut values = headers.get_all("perk-installation").iter();
    let id = values.next()?.to_str().ok()?;
    if values.next().is_some() || id.len() != 36 { return None; }
    let valid = id.bytes().enumerate().all(|(i, b)| match i {
        8 | 13 | 18 | 23 => b == b'-',
        14 => b == b'4',
        19 => matches!(b.to_ascii_lowercase(), b'8' | b'9' | b'a' | b'b'),
        _ => b.is_ascii_hexdigit(),
    });
    valid.then(|| Arc::from(id.to_ascii_lowercase()))
}

fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let id = value.strip_prefix("Bearer ").or_else(|| value.strip_prefix("bearer "))?.trim();
    if id.is_empty() { None } else { Some(id.to_owned()) }
}

fn native_result(to: &str, token: Option<String>, cookies: Vec<String>) -> Response<Body> {
    let body = serde_json::json!({ "redirect": to, "token": token }).to_string();
    let res = Response::builder().status(StatusCode::OK).header(header::CONTENT_TYPE, "application/json").header(header::CACHE_CONTROL, "no-store");
    apply_cookies(res, cookies).body(Body::from(body)).unwrap()
}

fn redirect(to: &str, cookies: Vec<String>) -> Response<Body> {
    let res = Response::builder()
        .status(StatusCode::SEE_OTHER)
        .header(header::LOCATION, HeaderValue::from_str(to).unwrap_or(HeaderValue::from_static("/")))
        .header(header::CACHE_CONTROL, "no-store");
    apply_cookies(res, cookies).body(Body::empty()).unwrap()
}

fn policies_from(sessions: &crate::config::SessionsConfig) -> Vec<CookiePolicy> {
    let mut primary = CookiePolicy::new(&sessions.cookie);
    if let Some(domain) = &sessions.domain {
        primary = primary.domain(domain.clone());
    }
    if let Some(minutes) = sessions.max_age_minutes {
        primary = primary.max_age(Duration::from_secs(minutes.saturating_mul(60)));
    }
    let mut out = vec![primary];
    for extra in &sessions.cookies {
        let mut policy = CookiePolicy::new(&extra.name);
        if let Some(domain) = &extra.domain {
            policy = policy.domain(domain.clone());
        }
        if let Some(minutes) = extra.max_age_minutes {
            policy = policy.max_age(Duration::from_secs(minutes.saturating_mul(60)));
        }
        out.push(policy);
    }
    out
}

fn request_host(headers: &HeaderMap) -> Option<String> {
    headers.get(header::HOST).and_then(|v| v.to_str().ok()).map(|h| normalize_host(h))
}

fn normalize_host(host: &str) -> String {
    let host = host.trim();
    let host = host.rsplit_once(':').filter(|(_, port)| port.bytes().all(|b| b.is_ascii_digit())).map(|(h, _)| h).unwrap_or(host);
    host.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase()
}

/// Builds one router that sends each request to the app whose [`App::host_name`]
/// matches the `Host` header. An app with no host names is the fallback, and
/// there can be only one of those.
pub async fn by_host<S: Send + Sync + 'static>(apps: Vec<App<S>>) -> Result<Router, Error> {
    let mut matched: Vec<(Vec<String>, Router)> = Vec::new();
    let mut fallback: Option<Router> = None;
    for app in apps {
        let hosts = app.hosts.clone();
        let router = app.into_router().await?;
        if hosts.is_empty() {
            if fallback.is_some() {
                return Err(Error::Internal("only one app can answer every host".into()));
            }
            fallback = Some(router);
        } else {
            matched.push((hosts, router));
        }
    }
    Ok(Router::new().fallback(move |req: axum::extract::Request| {
        let matched = matched.clone();
        let fallback = fallback.clone();
        async move {
            let host = request_host(req.headers()).unwrap_or_default();
            let chosen = matched.iter().find(|(hosts, _)| hosts.iter().any(|h| h == &host)).map(|(_, r)| r).or(fallback.as_ref());
            match chosen {
                Some(router) => router.clone().oneshot(req).await.unwrap_or_else(|_| error_page(&Error::Internal("the host router failed".into()))),
                None => error_page(&Error::NotFound),
            }
        }
    }))
}

fn error_page(e: &Error) -> Response<Body> {
    if matches!(e, Error::Upstream(_) | Error::Internal(_)) {
        eprintln!("perk: {e}");
    }
    error_html(e)
}

fn error_html(e: &Error) -> Response<Body> {
    let status = StatusCode::from_u16(e.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>{code}</title>{dev}</head>\
         <body><h1>{code}</h1><p>{msg}</p><p><a href=\"javascript:history.back()\">Go back</a></p></body></html>",
        code = status.as_u16(),
        msg = escape(e.public_message()),
        dev = crate::dev::script_tag(),
    );
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(html))
        .unwrap()
}

fn default_upload_limit() -> usize {
    usize::try_from(crate::config::DEFAULT_UPLOAD_LIMIT).unwrap_or(usize::MAX)
}

/// `8 MiB` when the limit is a whole number of mebibytes, otherwise the byte count.
fn upload_limit_text(bytes: usize) -> String {
    const MIB: usize = 1024 * 1024;
    if bytes >= MIB && bytes % MIB == 0 {
        format!("{} MiB", bytes / MIB)
    } else {
        format!("{bytes} bytes")
    }
}

fn upload_too_large(limit: usize) -> Error {
    Error::BadRequest(format!("upload is larger than {}", upload_limit_text(limit)))
}

fn multipart_error(err: axum::extract::multipart::MultipartError, limit: usize) -> Error {
    if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
        upload_too_large(limit)
    } else {
        Error::BadRequest("invalid upload".into())
    }
}

async fn read_submission(request: axum::extract::Request, limit: usize) -> Result<(HashMap<String, String>, Vec<Upload>), Error> {
    let ct = request.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
    if ct.starts_with("multipart/form-data") {
        let mut mp = axum::extract::Multipart::from_request(request, &()).await.map_err(|_| Error::BadRequest("invalid upload".into()))?;
        let mut fields = HashMap::new();
        let mut files = Vec::new();
        let mut total = 0usize;
        while let Some(field) = mp.next_field().await.map_err(|e| multipart_error(e, limit))? {
            let name = field.name().unwrap_or("").to_owned();
            let file_name = field.file_name().map(str::to_owned);
            let content_type = field.content_type().map(str::to_owned);
            let bytes = field.bytes().await.map_err(|e| multipart_error(e, limit))?;
            total = total.saturating_add(bytes.len());
            if total > limit {
                return Err(upload_too_large(limit));
            }
            if file_name.is_some() {
                files.push(Upload { name, file_name, content_type, bytes: bytes.to_vec() });
            } else {
                let text = String::from_utf8(bytes.to_vec()).map_err(|_| Error::BadRequest("a form field must be text".into()))?;
                fields.insert(name, text);
            }
        }
        return Ok((fields, files));
    }
    if ct.starts_with("application/x-www-form-urlencoded") || ct.is_empty() {
        let bytes = axum::body::to_bytes(request.into_body(), limit).await.map_err(|e| {
            if e.to_string().contains("length limit") {
                upload_too_large(limit)
            } else {
                Error::BadRequest("invalid form".into())
            }
        })?;
        let fields = serde_urlencoded::from_bytes(&bytes).map_err(|_| Error::BadRequest("invalid form".into()))?;
        return Ok((fields, Vec::new()));
    }
    Err(Error::BadRequest("this form must be URL-encoded or multipart".into()))
}

fn invalid_json(invalid: &Invalid, fields: &HashMap<String, String>) -> Response<Body> {
    let mut values = fields.clone();
    values.remove("_csrf");
    let errors: HashMap<&str, &str> = invalid.errors.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let body = serde_json::json!({ "errors": errors, "values": values }).to_string();
    Response::builder()
        .status(StatusCode::BAD_REQUEST)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(body))
        .unwrap()
}

fn invalid_page(invalid: &Invalid) -> Response<Body> {
    let items: String = invalid.errors.iter().map(|(f, m)| format!("<li>{}: {}</li>", escape(f), escape(m))).collect();
    let html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>400</title></head>\
         <body><h1>400</h1><ul>{items}</ul><p><a href=\"javascript:history.back()\">Go back</a></p></body></html>"
    );
    Response::builder().status(StatusCode::BAD_REQUEST).header(header::CONTENT_TYPE, "text/html; charset=utf-8").header(header::CACHE_CONTROL, "no-store").body(Body::from(html)).unwrap()
}

fn form_page(headers: &HeaderMap) -> Option<axum::http::Uri> {
    let referer = headers.get(header::REFERER)?.to_str().ok()?;
    let uri = referer.parse::<axum::http::Uri>().ok()?;
    let host = headers.get(header::HOST)?.to_str().ok()?;
    if !matches!(uri.scheme_str(), Some("http" | "https"))
        || !uri.authority()?.as_str().eq_ignore_ascii_case(host)
        || uri.path().starts_with("//") || uri.path().contains('\\')
    {
        return None;
    }
    Some(uri)
}

impl<S: Send + Sync + 'static> Shared<S> {
    async fn rerender(&self, headers: &HeaderMap, ctx: &RequestContext<S>, fields: &HashMap<String, String>, invalid: &Invalid) -> Response<Body> {
        let mut values = fields.clone();
        values.remove("_csrf");
        ctx.set_form_feedback(invalid.errors.clone(), values);
        let Some(uri) = form_page(headers) else {
            return invalid_page(invalid);
        };
        let path = crate::site::normalize(uri.path());
        let Some((index, params)) = crate::site::match_route(&self.routes, path) else {
            return invalid_page(invalid);
        };
        let route = &self.routes[index];
        let render = route.render;
        let input = RouteInput { params, query: query_pairs(uri.query().unwrap_or("")) };
        if let Some(response) = self.check_guards(ctx, MatchedRoute::html(route, path, &input)).await {
            return response;
        }
        match render(ctx, &input).await {
            Ok(page) => html_response(page, ctx),
            Err(e) => self.error(&e, Some(ctx)).await,
        }
    }
}

fn json_error(e: &Error) -> Response<Body> {
    if matches!(e, Error::Upstream(_) | Error::Internal(_)) {
        eprintln!("perk: {e}");
    }
    let body = serde_json::json!({ "error": e.public_message() }).to_string();
    Response::builder()
        .status(StatusCode::from_u16(e.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(body))
        .unwrap()
}

/// The HTML document around a page body, with only a title in its head.
///
/// `css` lists stylesheet URLs in cascade order: app-wide sheets (such as
/// Tailwind) first, then the page's own `<style>` block.
pub fn document(title: &str, css: &[&str], body: &str, payload: Option<&str>, js: Option<&str>) -> String {
    let mut head = crate::Head::new();
    head.title(0, None, escape(title));
    document_with(&head, css, body, payload, js)
}

/// The HTML document around a page body, with the head the page built.
/// Called by generated code.
pub fn document_with(head: &crate::Head, css: &[&str], body: &str, payload: Option<&str>, js: Option<&str>) -> String {
    document_parts(head, css, body, payload, js).0
}

#[doc(hidden)]
pub fn document_parts(head: &crate::Head, css: &[&str], body: &str, payload: Option<&str>, js: Option<&str>) -> (String, usize) {
    let mut out = String::with_capacity(body.len() + 1024);
    out.push_str("<!doctype html>\n");
    out.push_str(&head.html_open());
    out.push_str("\n<head>\n");
    head.write(&mut out);
    out.push_str(&crate::dev::script_tag());
    for css in css {
        out.push_str(&format!("<link rel=\"stylesheet\" href=\"{css}\">\n"));
    }
    if let Some(js) = js {
        out.push_str(&format!("<link rel=\"modulepreload\" href=\"{js}\">\n"));
    }
    out.push_str("</head>\n");
    out.push_str(&head.body_open());
    out.push('\n');
    let start = out.len();
    out.push_str(body);
    if let Some(p) = payload {
        out.push_str("\n<script type=\"application/json\" id=\"perk-payload\">");
        out.push_str(p);
        out.push_str("</script>");
    }
    if let Some(js) = js {
        out.push_str(&format!("\n<script type=\"module\" src=\"{js}\"></script>"));
    }
    out.push_str("\n</body>\n</html>\n");
    (out, start)
}

#[cfg(test)]
mod form_tests {
    use std::time::Duration;

    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    use super::*;
    use crate::data::RouteInput;
    use crate::Error;

    fn page<'a>(ctx: &'a crate::RequestContext<()>, _: &'a RouteInput) -> crate::BoxFut<'a, Result<Page, Error>> {
        Box::pin(async move {
            Ok(Page {
                stream: None,
                html: format!("TOKEN={} ERR={} VAL={}", ctx.csrf_token(), ctx.form_field("error", "name"), ctx.form_field("value", "name")),
                sources_time: Duration::ZERO,
                render_time: Duration::ZERO,
            })
        })
    }

    async fn save(_ctx: crate::RequestContext<()>, form: Form) -> Result<Outcome, Error> {
        match form.file("cover") {
            Some(file) if file.bytes == b"hi" => Ok(Outcome::Redirect(Redirect("/saved".into()))),
            Some(_) => Ok(Outcome::Invalid(Invalid::field("cover", "wrong"))),
            None if form.get("name") != Some("ok") => Ok(Outcome::Invalid(Invalid::field("name", "required"))),
            None => Ok(Outcome::Redirect(Redirect("/saved".into()))),
        }
    }

    fn app() -> App<()> {
        let route = Route {
            path: "/edit",
            params: &[],
            optional: &[],
            prerender: false,
            trailing_slash: "never",
            layouts: &[], error_pages: vec![],
            render: page,
            data: None,
            native_data: None,
            js_bytes: 0,
            css_bytes: 0,
        };
        App::new(
            Manifest {
                endpoints: vec![],
                routes: vec![route],
                assets: Vec::new(),
                public: Vec::new(),
                screens: Vec::new(),
                native_data: Vec::new(),
                not_found: None,
                error_page: None,
                native_not_found: None,
                static_output: false,
            },
            (),
        )
        .action("/save", save)
    }

    fn cookie_of(header: &str) -> String {
        header.split(';').next().unwrap().to_owned()
    }

    #[tokio::test]
    async fn enhanced_form_preserves_browser_checks_and_negotiates_results() {
        use serde_json::json;
        let router = app()
            .login_path("/sign-in")
            .action("/profile", |ctx, form| async move {
                match form.get("submit") {
                    Some("save") => Ok(Outcome::Success(Redirect::to("/edit"))),
                    Some("redirect") => Ok(Outcome::Redirect(Redirect::to("/edit"))),
                    Some("logout") => {
                        ctx.logout();
                        Ok(Outcome::Success(Redirect::to("/sign-in")))
                    }
                    _ => Err(Error::Unauthorized),
                }
            })
            .into_router()
            .await
            .unwrap();
        let get = router
            .clone()
            .oneshot(Request::builder().uri("/edit").header("host", "example.com").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let cookie = cookie_of(get.headers()["set-cookie"].to_str().unwrap());
        let html = String::from_utf8(axum::body::to_bytes(get.into_body(), 65536).await.unwrap().to_vec()).unwrap();
        let token = html.split("TOKEN=").nth(1).unwrap().split(' ').next().unwrap();
        let request = |path: &str, origin: &str| {
            Request::builder()
                .method("POST")
                .uri(path)
                .header("host", "example.com")
                .header("origin", origin)
                .header("cookie", &cookie)
        };
        let urlencoded = |path: &str, client: &str, origin: &str, body: String| {
            let builder = request(path, origin).header("content-type", "application/x-www-form-urlencoded");
            let builder = if client.is_empty() { builder } else { builder.header("perk-client", client) };
            router.clone().oneshot(builder.body(Body::from(body)).unwrap())
        };
        async fn result(res: Response<Body>, status: u16) -> serde_json::Value {
            assert_eq!(res.status(), status);
            assert_eq!(res.headers()["cache-control"], "no-store");
            assert_eq!(res.headers()["content-type"], "application/json");
            serde_json::from_slice(&axum::body::to_bytes(res.into_body(), 65536).await.unwrap()).unwrap()
        }
        let origin = "http://example.com";
        let save = format!("_csrf={token}&submit=save");
        let plain = urlencoded("/profile", "", origin, save.clone()).await.unwrap();
        assert_eq!(plain.status(), 303);
        assert_eq!(plain.headers()["location"], "/edit");
        let native = urlencoded("/profile", "native", origin, "submit=save".into()).await.unwrap();
        let native = result(native, 200).await;
        assert_eq!(native["redirect"], "/edit");
        assert!(native.get("token").is_some() && native.get("type").is_none());

        let background = |body| router.clone().oneshot(
            request("/profile", origin)
                .header("content-type", "application/x-www-form-urlencoded")
                .header("perk-client", "native")
                .header("perk-save", "1")
                .body(Body::from(body)).unwrap()
        );
        assert_eq!(result(background("submit=save").await.unwrap(), 200).await, json!({"type":"success"}));
        assert_eq!(background("submit=redirect").await.unwrap().status(), 400);

        let bad_origin = urlencoded("/profile", "enhanced", "https://other.example", save.clone()).await.unwrap();
        assert_eq!(result(bad_origin, 403).await["type"], "error");
        let post = |path: &str, body| urlencoded(path, "enhanced", origin, body);
        assert_eq!(result(post("/profile", "submit=save".into()).await.unwrap(), 400).await["type"], "error");
        assert_eq!(result(post("/profile", save.clone()).await.unwrap(), 200).await, json!({"type":"success"}));
        assert_eq!(
            result(post("/profile", format!("_csrf={token}")).await.unwrap(), 401).await,
            json!({"type":"expired","location":"/sign-in"})
        );
        let invalid = post("/save", format!("_csrf={token}&name=Ada&submit=save")).await.unwrap();
        assert_eq!(
            result(invalid, 400).await,
            json!({"type":"failure","errors":{"name":"required"},"values":{"name":"Ada","submit":"save"}})
        );

        let body = format!(
            "--b\r\nContent-Disposition: form-data; name=\"_csrf\"\r\n\r\n{token}\r\n--b\r\nContent-Disposition: form-data; name=\"cover\"; filename=\"c.txt\"\r\nContent-Type: text/plain\r\n\r\nhi\r\n--b--\r\n"
        );
        let upload = request("/save", origin)
            .header("perk-client", "enhanced")
            .header("content-type", "multipart/form-data; boundary=b")
            .body(Body::from(body))
            .unwrap();
        assert_eq!(
            result(router.clone().oneshot(upload).await.unwrap(), 200).await,
            json!({"type":"redirect","location":"/saved"})
        );

        let logout = post("/profile", format!("_csrf={token}&submit=logout")).await.unwrap();
        assert!(logout.headers().contains_key("set-cookie"));
        assert_eq!(result(logout, 200).await, json!({"type":"redirect","location":"/sign-in"}));
        assert_eq!(
            result(post("/profile", save).await.unwrap(), 401).await,
            json!({"type":"expired","location":"/sign-in"})
        );
    }

    #[tokio::test]
    async fn invalid_rerenders_the_form() {
        let router = app().into_router().await.unwrap();
        let get = router
            .clone()
            .oneshot(Request::builder().uri("/edit").header("host", "example.com").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let set = get.headers().get("set-cookie").unwrap().to_str().unwrap().to_owned();
        let body = axum::body::to_bytes(get.into_body(), 64 * 1024).await.unwrap();
        let html = String::from_utf8(body.to_vec()).unwrap();
        let token = html.split("TOKEN=").nth(1).unwrap().split(' ').next().unwrap();
        let post = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/save")
                    .header("host", "example.com")
                    .header("origin", "http://example.com")
                    .header("referer", "http://example.com/edit")
                    .header("cookie", cookie_of(&set))
                    .header("content-type", "application/x-www-form-urlencoded")
                    .body(Body::from(format!("_csrf={token}&name=Ada")))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(post.status(), StatusCode::OK);
        let again = axum::body::to_bytes(post.into_body(), 64 * 1024).await.unwrap();
        let html = String::from_utf8(again.to_vec()).unwrap();
        assert!(html.contains("ERR=required"), "{html}");
        assert!(html.contains("VAL=Ada"), "{html}");
    }

    #[tokio::test]
    async fn json_command_returns_json() {
        let router = app()
            .command("/api/note", |_ctx, body| async move {
                let text = body.get("text").and_then(|v| v.as_str()).unwrap_or("").to_owned();
                if text.is_empty() {
                    Err(Error::BadRequest("text is required".into()))
                } else {
                    Ok(serde_json::json!({ "saved": text }))
                }
            })
            .into_router()
            .await
            .unwrap();
        let post = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/note")
                    .header("host", "example.com")
                    .header("content-type", "application/json")
                    .body(Body::from("{\"text\":\"hi\"}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(post.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(post.into_body(), 64 * 1024).await.unwrap();
        assert!(String::from_utf8(bytes.to_vec()).unwrap().contains("hi"));
    }

    /// `GET` or `POST` as a phone app would send it.
    async fn native_request(router: &Router, method: &str, uri: &str, version: Option<&str>) -> (StatusCode, String) {
        let mut request = Request::builder().method(method).uri(uri).header("host", "example.com").header("perk-client", "native");
        if let Some(version) = version {
            request = request.header("perk-app-version", version);
        }
        if method == "POST" {
            request = request.header("content-type", "application/x-www-form-urlencoded");
        }
        let response = router.clone().oneshot(request.body(Body::from(if method == "POST" { "name=ok" } else { "" })).unwrap()).await.unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn mobile_delivery_rechecks_owner_ranges_and_minimum_versions() {
        let router = app().native_min_version("0.9")
            .action("/demo", |ctx, form| async move {
                ctx.login(form.get("name").unwrap_or("guest").to_string());
                Ok(Redirect::to("/"))
            })
            .download("/guide", |ctx| async move { Ok(format!("{}🍐", ctx.require_user()?.id)) })
            .purchase("/verify", |ctx, claim| async move {
                if ctx.require_user()?.id != "first" || claim.product != "full"
                    || claim.evidence != "test-only" || claim.store != crate::Store::Apple {
                    return Err(Error::Forbidden);
                }
                Ok(())
            })
            .into_router().await.unwrap();
        let request = |method: &str, path: &str| Request::builder().method(method).uri(path)
            .header("host","example.com").header("perk-client","native").header("perk-app-version","0.9");
        let read = |res: Response<Body>| async move {
            axum::body::to_bytes(res.into_body(), 65536).await.unwrap()
        };
        let login = |name: &str| {
            let req = request("POST","/demo").header("content-type","application/x-www-form-urlencoded")
                .body(Body::from(format!("name={name}"))).unwrap();
            let router = router.clone();
            async move {
                let res = router.oneshot(req).await.unwrap();
                let data: serde_json::Value = serde_json::from_slice(&read(res).await).unwrap();
                format!("Bearer {}", data["token"].as_str().unwrap())
            }
        };
        let first = login("first").await;
        let second = login("second").await;
        let fetch = |token: &str, range: &str, tag: Option<&str>| {
            let mut req = request("GET","/guide").header("authorization",token).header("range",range);
            if let Some(tag) = tag { req = req.header("if-range",tag); }
            router.clone().oneshot(req.body(Body::empty()).unwrap())
        };
        for (method,path) in [("GET","/guide"),("POST","/verify")] {
            let (status,_) = native_request(&router,method,path,Some("0.8")).await;
            assert_eq!(status, StatusCode::UPGRADE_REQUIRED);
        }
        assert_eq!(fetch("Bearer stale","bytes=0-1",None).await.unwrap().status(),401);
        let start = fetch(&first,"bytes=0-5",None).await.unwrap();
        assert_eq!(start.status(),206);
        assert_eq!(start.headers()["content-range"],"bytes 0-5/9");
        assert_eq!(start.headers()["cache-control"],"private, no-store");
        let tag = start.headers()["etag"].to_str().unwrap().to_string();
        let mut bytes = read(start).await.to_vec();
        let end = fetch(&first,"bytes=6-",Some(&tag)).await.unwrap();
        assert_eq!(end.status(),206);
        bytes.extend_from_slice(&read(end).await);
        assert_eq!(bytes, "first🍐".as_bytes());
        let other = fetch(&second,"bytes=6-",Some(&tag)).await.unwrap();
        assert_eq!(other.status(),200);
        assert_eq!(read(other).await.as_ref(),"second🍐".as_bytes());
        assert_eq!(fetch(&first,"bytes=9-",None).await.unwrap().status(),416);
        let submit = |token: &str, body: serde_json::Value| {
            let req = request("POST","/verify").header("authorization",token)
                .header("content-type","application/json").body(Body::from(body.to_string())).unwrap();
            router.clone().oneshot(req)
        };
        let mut claim = serde_json::json!({"store":"apple","product":"full","operation":"restore","evidence":"test-only"});
        assert_eq!(submit("Bearer stale",claim.clone()).await.unwrap().status(),401);
        assert_eq!(submit(&second,claim.clone()).await.unwrap().status(),403);
        for _ in 0..2 {
            let reply = submit(&first,claim.clone()).await.unwrap();
            assert_eq!(reply.status(), 200);
            assert_eq!(read(reply).await.as_ref(),br#"{"granted":true}"#);
        }
        claim["granted"] = serde_json::Value::Bool(true);
        assert_eq!(submit(&first,claim).await.unwrap().status(),400);
    }

    #[tokio::test]
    async fn native_expected_profile_uses_the_authenticated_session() {
        let router = app()
            .action("/start", |ctx, _| async move {
                ctx.login("member");
                ctx.insert("active", "one")?;
                Ok(Redirect::to("/"))
            })
            .command("/check", |ctx, _| async move {
                let profile = ctx.require_profile("active")?;
                assert_eq!(profile, "one");
                assert!(ctx.is_personalised());
                ctx.insert("active", "two")?;
                assert!(matches!(ctx.require_profile("active"), Err(Error::Forbidden)));
                Ok(serde_json::json!({"status":"success"}))
            })
            .download("/read", |ctx| async move { ctx.require_profile("active") })
            .into_router().await.unwrap();
        let req = Request::post("/start").header("host", "example.com").header("perk-client", "native")
            .header("content-type", "application/x-www-form-urlencoded").body(Body::empty()).unwrap();
        let body = axum::body::to_bytes(router.clone().oneshot(req).await.unwrap().into_body(), 1024).await.unwrap();
        let token = serde_json::from_slice::<serde_json::Value>(&body).unwrap()["token"].as_str().unwrap().to_string();
        let send = |write: bool, expected: &[&str]| {
            let mut req = if write { Request::post("/check") } else { Request::get("/read") }
                .header("host","example.com").header("perk-client","native")
                .header("authorization", format!("Bearer {token}")).header("content-type","application/json");
            for id in expected { req = req.header("perk-expected-profile", *id); }
            router.clone().oneshot(req.body(Body::empty()).unwrap())
        };
        for write in [true, false] {
            for ids in [&[][..], &["two"], &["one", "one"], &["bad key"]] {
                assert_eq!(send(write, ids).await.unwrap().status(), 403);
            }
        }
        assert_eq!(send(false, &["one"]).await.unwrap().status(), 200);
        assert_eq!(send(true, &["one"]).await.unwrap().status(), 200);
        assert_eq!(send(false, &["one"]).await.unwrap().status(), 403);
        assert_eq!(send(true, &["one"]).await.unwrap().status(), 403);
        assert_eq!(send(false, &["two"]).await.unwrap().status(), 200);
    }

    #[tokio::test]
    async fn native_upload_consumes_large_files_in_chunks() {
        const MAX: usize = 50 * 1024 * 1024;
        let make = |limit| app().upload_limit(limit).stream_upload("/import", |_, mut form| async move {
            let invalid = |_| Error::BadRequest("invalid multipart".into());
            let mut field = form.next_field().await.map_err(invalid)?.unwrap();
            assert_eq!(field.name(), Some("file"));
            let mut received = 0;
            while let Some(bytes) = field.chunk().await.map_err(invalid)? {
                assert!(bytes.len() <= 131072);
                received += bytes.len();
                if received > MAX { return Err(Error::BadRequest("file too large".into())); }
            }
            assert_eq!(received, MAX);
            Ok(())
        });
        let send = |extra: usize| {
            use futures_util::{StreamExt, stream};
            let body = stream::iter(0..803).map(move |index| {
                let bytes = match index {
                    0 => b"--abc\r\nContent-Disposition: form-data; name=\"file\"; filename=\"test.txt\"\r\n\r\n".to_vec(),
                    801 => vec![0; extra],
                    802 => b"\r\n--abc--\r\n".to_vec(),
                    _ => vec![42; 65536],
                };
                Ok::<_, std::io::Error>(bytes)
            });
            Request::post("/import").header("host","example.com").header("perk-client","native")
                .header("content-type","multipart/form-data; boundary=abc").body(Body::from_stream(body)).unwrap()
        };
        let router = make(MAX + 1024).into_router().await.unwrap();
        assert_eq!(router.clone().oneshot(send(0)).await.unwrap().status(), 200);
        assert_eq!(router.oneshot(send(1)).await.unwrap().status(), 400);
        assert_eq!(make(MAX).into_router().await.unwrap().oneshot(send(0)).await.unwrap().status(), 400);
    }

    #[tokio::test]
    async fn native_installation_is_metadata_only() {
        let id = "dce72eb6-4d45-4ea7-bda7-4403cc40d827";
        let mut headers = HeaderMap::new();
        headers.insert("perk-installation", id.parse().unwrap());
        assert!(native_installation(&headers).is_none());
        headers.insert("perk-client", "native".parse().unwrap());
        assert_eq!(native_installation(&headers).as_deref(), Some(id));
        headers.append("perk-installation", id.parse().unwrap());
        assert!(native_installation(&headers).is_none());
        for invalid in ["", "not-a-uuid", "dce72eb6-4d45-1ea7-bda7-4403cc40d827", "dce72eb6-4d45-4ea7-0da7-4403cc40d827"] {
            headers.insert("perk-installation", invalid.parse().unwrap());
            assert!(native_installation(&headers).is_none());
        }
        let router = app().action("/probe", move |ctx, _| async move {
            assert_eq!(ctx.clone().installation_id(), Some(id));
            assert!(ctx.is_personalised() && ctx.user().is_none());
            Ok(Redirect::to("/"))
        }).into_router().await.unwrap();
        let req = Request::post("/probe").header("host","example.com").header("perk-client","native")
            .header("content-type","application/x-www-form-urlencoded")
            .header("perk-installation",id.to_ascii_uppercase()).body(Body::empty()).unwrap();
        assert_eq!(router.oneshot(req).await.unwrap().status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn an_app_older_than_the_minimum_is_told_to_update() {
        let config = crate::Config::parse("[native]\nname = \"Todos\"\nmin_version = \"1.2.0\"\n", "perk.toml").unwrap();
        let router = app().configure(&config).into_router().await.unwrap();

        for old in [Some("1.1.9"), Some("1.1"), Some("0.9.0"), Some("soon"), None] {
            let (status, body) = native_request(&router, "POST", "/save", old).await;
            assert_eq!(status, StatusCode::UPGRADE_REQUIRED, "{old:?}");
            let json: serde_json::Value = serde_json::from_str(&body).unwrap();
            assert_eq!(json["error"], "Update Todos to keep using it.");
            assert_eq!(json["min_version"], "1.2.0");
        }
        for new in ["1.2.0", "1.2", "1.10.0", "2"] {
            let (status, body) = native_request(&router, "POST", "/save", Some(new)).await;
            assert_eq!(status, StatusCode::OK, "{new}: {body}");
            assert!(body.contains("/saved"), "{body}");
        }

        // Data asked for as the phone, with or without the header, is gated too.
        let (status, _) = native_request(&router, "GET", "/edit/__data.json?__client=native", Some("1.0.0")).await;
        assert_eq!(status, StatusCode::UPGRADE_REQUIRED);
        let no_header = Request::builder().uri("/nowhere/__data.json?a=1&__client=native").header("host", "example.com").body(Body::empty()).unwrap();
        assert_eq!(router.clone().oneshot(no_header).await.unwrap().status(), StatusCode::UPGRADE_REQUIRED);

        // A browser is never asked for a version.
        let page = router.oneshot(Request::builder().uri("/edit").header("host", "example.com").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(page.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn without_a_minimum_every_app_is_answered() {
        let router = app().into_router().await.unwrap();
        let (status, _) = native_request(&router, "POST", "/save", None).await;
        assert_eq!(status, StatusCode::OK);
        // The builder call wins over the file, before or after it.
        let config = crate::Config::parse("[native]\nmin_version = \"3.0.0\"\n", "perk.toml").unwrap();
        let router = app().native_min_version("1.0").configure(&config).into_router().await.unwrap();
        let (status, _) = native_request(&router, "POST", "/save", Some("1.0.0")).await;
        assert_eq!(status, StatusCode::OK);
        let (status, body) = native_request(&router, "POST", "/save", Some("0.9")).await;
        assert_eq!(status, StatusCode::UPGRADE_REQUIRED);
        assert!(body.contains("no longer supported"), "{body}");
    }

    #[test]
    fn native_screens_lists_every_screen() {
        let mut app = app();
        assert_eq!(app.native_screens(), "{\"v\":1,\"screens\":[],\"not_found\":null}\n");
        app.manifest.screens.push(Screen { path: "/blog/{slug}", layouts: &[], params: &["slug"], optional: &[], document: r#"{"v":1,"state":{},"style":[],"tree":[]}"# });
        app.manifest.native_not_found = Some(r#"{"v":1,"state":{},"style":[],"tree":[{"text":"gone"}]}"#);
        assert_eq!(
            app.native_screens(),
            r#"{"v":1,"screens":[{"path":"/blog/{slug}","params":["slug"],"optional":[],"document":{"v":1,"state":{},"style":[],"tree":[]}}],"not_found":{"v":1,"state":{},"style":[],"tree":[{"text":"gone"}]}}"#.to_owned() + "\n"
        );
    }

    #[tokio::test]
    async fn multipart_file_reaches_the_action() {
        let router = app().into_router().await.unwrap();
        let body = "--b\r\nContent-Disposition: form-data; name=\"cover\"; filename=\"c.txt\"\r\nContent-Type: text/plain\r\n\r\nhi\r\n--b--\r\n";
        let post = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/save")
                    .header("host", "example.com")
                    .header("perk-client", "native")
                    .header("content-type", "multipart/form-data; boundary=b")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(post.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(post.into_body(), 64 * 1024).await.unwrap();
        let json = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(json.contains("/saved"), "{json}");
    }

    #[tokio::test]
    async fn upload_command_returns_json_for_a_native_multipart_post() {
        let router = app()
            .upload_command("/store", |_, form| async move {
                match form.file("image") {
                    Some(file) if file.bytes == b"hi" && form.get("kind") == Some("cover") => {
                        Ok(serde_json::json!({"status":"success","data":{"bytes": file.bytes.len()}}))
                    }
                    _ => Err(Error::BadRequest("Choose an image".into())),
                }
            })
            .into_router()
            .await
            .unwrap();
        let body = "--b\r\nContent-Disposition: form-data; name=\"kind\"\r\n\r\ncover\r\n--b\r\nContent-Disposition: form-data; name=\"image\"; filename=\"c.txt\"\r\nContent-Type: text/plain\r\n\r\nhi\r\n--b--\r\n";
        let post = |native: bool| {
            let body = body.to_owned();
            let router = router.clone();
            async move {
                let mut request = Request::builder()
                    .method("POST")
                    .uri("/store")
                    .header("host", "example.com")
                    .header("content-type", "multipart/form-data; boundary=b");
                if native {
                    request = request.header("perk-client", "native");
                }
                router.oneshot(request.body(Body::from(body)).unwrap()).await.unwrap()
            }
        };
        let denied = post(false).await;
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);
        let ok = post(true).await;
        assert_eq!(ok.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(ok.into_body(), 64 * 1024).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json, serde_json::json!({"status":"success","data":{"bytes": 2}}));
    }

    #[tokio::test]
    async fn the_upload_limit_rejects_a_larger_body_and_names_the_size() {
        let body = "--b\r\nContent-Disposition: form-data; name=\"cover\"; filename=\"c.txt\"\r\nContent-Type: text/plain\r\n\r\nhi\r\n--b--\r\n";
        let post = |limit: usize| {
            let body = body.to_owned();
            async move {
                app().upload_limit(limit)
                    .into_router()
                    .await
                    .unwrap()
                    .oneshot(
                        Request::builder()
                            .method("POST")
                            .uri("/save")
                            .header("host", "example.com")
                            .header("perk-client", "native")
                            .header("content-type", "multipart/form-data; boundary=b")
                            .body(Body::from(body))
                            .unwrap(),
                    )
                    .await
                    .unwrap()
            }
        };
        let small = post(8).await;
        assert_eq!(small.status(), StatusCode::BAD_REQUEST);
        let bytes = axum::body::to_bytes(small.into_body(), 64 * 1024).await.unwrap();
        let json = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(json.contains("upload is larger than 8 bytes"), "{json}");

        let room = post(1024).await;
        assert_eq!(room.status(), StatusCode::OK);
    }
}

#[cfg(test)]
mod error_page_tests {
    use std::time::Duration;

    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    use super::*;
    use crate::data::RouteInput;

    fn missing<'a>(_: &'a RequestContext<()>, _: &'a RouteInput) -> crate::BoxFut<'a, Result<Page, Error>> {
        Box::pin(async { Ok(Page { stream: None, html: "MISSING".into(), sources_time: Duration::ZERO, render_time: Duration::ZERO }) })
    }

    fn forbid<'a>(_: &'a RequestContext<()>, _: &'a RouteInput) -> crate::BoxFut<'a, Result<Page, Error>> {
        Box::pin(async { Err(Error::Forbidden) })
    }

    fn explode<'a>(_: &'a RequestContext<()>, _: &'a RouteInput) -> crate::BoxFut<'a, Result<Page, Error>> {
        Box::pin(async { Err(Error::Internal("secret detail".into())) })
    }

    fn show<'a>(_: &'a RequestContext<()>, input: &'a RouteInput) -> crate::BoxFut<'a, Result<Page, Error>> {
        let status = input.param("status").to_owned();
        let message = input.param("message").to_owned();
        Box::pin(async move {
            if status == "500" {
                return Err(Error::Internal("the error page broke".into()));
            }
            Ok(Page { stream: None, html: format!("ERR {status} {message}"), sources_time: Duration::ZERO, render_time: Duration::ZERO })
        })
    }

    fn route(path: &'static str, render: RenderFn<()>) -> Route<()> {
        Route { path, params: &[], optional: &[], trailing_slash: "never", layouts: &[], error_pages: vec![], prerender: false, render, data: None, native_data: None, js_bytes: 0, css_bytes: 0 }
    }

    async fn body(res: Response<Body>) -> String {
        let bytes = axum::body::to_bytes(res.into_body(), 64 * 1024).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    #[tokio::test]
    async fn files_and_data_take_precedence_over_catch_all_pages() {
        let mut rest = route("/{*parts}", missing);
        rest.params = &["parts"];
        rest.trailing_slash = "always";
        let mut either = route("/both", missing);
        either.trailing_slash = "ignore";
        let router = App::new(Manifest {
                endpoints: vec![],
            routes: vec![rest, either],
            assets: vec![Asset { path: "/app.js", body: "script", content_type: "text/javascript" }],
            public: vec![], screens: vec![], native_data: vec![],
            not_found: None, error_page: None, native_not_found: None, static_output: false,
        }, ()).into_router().await.unwrap();
        let visit = |path: &str| router.clone().oneshot(Request::get(path).body(Body::empty()).unwrap());
        let data = visit("/posts/__data.json/?__only=posts").await.unwrap();
        assert_eq!(data.status(), StatusCode::PERMANENT_REDIRECT);
        assert_eq!(data.headers()["location"], "/posts/__data.json?__only=posts");
        assert_eq!(visit("/posts/__data.json").await.unwrap().status(), StatusCode::NOT_FOUND);
        assert_eq!(body(visit("/app.js").await.unwrap()).await, "script");
        assert_eq!(visit("/posts").await.unwrap().headers()["location"], "/posts/");
        for path in ["/both", "/both/"] {
            assert_eq!(visit(path).await.unwrap().status(), StatusCode::OK);
        }
    }

    #[tokio::test]
    async fn error_perk_renders_the_status_and_falls_back_when_it_fails() {
        let router = App::new(
            Manifest {
                endpoints: vec![],
                routes: vec![route("/nope", forbid), route("/boom", explode)],
                assets: Vec::new(),
                public: Vec::new(),
                screens: Vec::new(),
                native_data: Vec::new(),
                not_found: Some(missing),
                error_page: Some(show),
                native_not_found: None,
                static_output: false,
            },
            (),
        )
        .into_router()
        .await
        .unwrap();

        let gone = router.clone().oneshot(Request::builder().uri("/missing").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(gone.status(), StatusCode::NOT_FOUND);
        assert_eq!(body(gone).await, "MISSING");

        let forbidden = router.clone().oneshot(Request::builder().uri("/nope").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);
        assert_eq!(forbidden.headers().get("cache-control").unwrap(), "no-store");
        assert_eq!(body(forbidden).await, "ERR 403 You don't have access to this.");

        let broken = router.oneshot(Request::builder().uri("/boom").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(broken.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let html = body(broken).await;
        assert!(html.contains("Something went wrong."), "{html}");
        assert!(!html.contains("secret detail"), "{html}");
        assert!(!html.contains("the error page broke"), "{html}");
    }
}
