//! Turns a compiled manifest plus application actions into an HTTP service.

use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::RawQuery;
use axum::http::{HeaderMap, HeaderValue, Response, StatusCode, header};
use axum::routing::{get, post};

use crate::context::RequestContext;
use crate::data::{Data, RouteInput};
use crate::error::Error;
use crate::js::escape;
use crate::session::SessionStore;

pub type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A rendered page plus the timings the renderer measured.
pub struct Page {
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
    /// The dynamic segments' names, in path order. `path` has `{name}` for each.
    pub params: &'static [&'static str],
    pub prerender: bool,
    pub render: RenderFn<S>,
    /// The page's data endpoint, when it loads any source.
    pub data: Option<DataFn<S>>,
    /// Browser JavaScript this route loads (runtime plus page module), in bytes.
    pub js_bytes: usize,
    pub css_bytes: usize,
}

pub struct Asset {
    pub path: &'static str,
    pub content_type: &'static str,
    pub body: &'static str,
}

/// Everything the compiler generated for an application.
pub struct Manifest<S> {
    pub routes: Vec<Route<S>>,
    pub assets: Vec<Asset>,
}

/// Submitted form fields.
#[derive(Debug, Default, Clone)]
pub struct Form(pub HashMap<String, String>);

impl Form {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }
}

/// What an action does once it succeeds: redirect with 303 See Other.
pub struct Redirect(pub String);

impl Redirect {
    pub fn to(path: impl Into<String>) -> Self {
        Redirect(path.into())
    }
}

type ActionFn<S> = Arc<dyn Fn(RequestContext<S>, Form) -> BoxFut<'static, Result<Redirect, Error>> + Send + Sync>;

pub struct App<S> {
    manifest: Manifest<S>,
    state: Arc<S>,
    actions: Vec<(String, ActionFn<S>)>,
    sessions: SessionStore,
    secure_cookies: bool,
    login_path: String,
    /// Settings the app set with a builder call; [`App::configure`] leaves
    /// these alone.
    set_by_code: SetByCode,
}

#[cfg(test)]
#[path = "app_config_tests.rs"]
mod config_tests;

#[derive(Default)]
struct SetByCode {
    secure_cookies: bool,
    login_path: bool,
    sessions: bool,
}

struct Shared<S> {
    state: Arc<S>,
    sessions: SessionStore,
    secure_cookies: bool,
    login_path: String,
}

impl<S> Shared<S> {
    fn context(&self, headers: &HeaderMap) -> RequestContext<S> {
        let cookie = headers.get(header::COOKIE).and_then(|v| v.to_str().ok());
        RequestContext::new(self.state.clone(), self.sessions.clone(), cookie, self.secure_cookies)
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
}

impl<S: Send + Sync + 'static> App<S> {
    pub fn new(manifest: Manifest<S>, state: S) -> Self {
        Self {
            manifest,
            state: Arc::new(state),
            actions: Vec::new(),
            sessions: match crate::dev::session_file() {
                Some(path) => SessionStore::persistent(path),
                None => SessionStore::default(),
            },
            secure_cookies: true,
            login_path: "/login".into(),
            set_by_code: SetByCode::default(),
        }
    }

    /// Applies the runtime settings of `perk.toml` (`[server]` and
    /// `[sessions]`), usually from [`config!`](crate::config!). A builder
    /// call such as [`App::secure_cookies`] wins over the file, whether it
    /// comes before or after this.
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
        // Under `perk dev` the dev session file stays in charge.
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

    pub fn login_path(mut self, path: impl Into<String>) -> Self {
        self.login_path = path.into();
        self.set_by_code.login_path = true;
        self
    }

    /// Replaces the in-memory session store. [`SessionStore::persistent`](crate::SessionStore::persistent)
    /// keeps sessions across a process restart. Under `perk dev` the dev
    /// session file stays in charge, so a rebuild does not sign visitors out.
    pub fn session_store(mut self, store: SessionStore) -> Self {
        if crate::dev::session_file().is_none() {
            self.sessions = store;
        }
        self.set_by_code.sessions = true;
        self
    }

    /// Registers a form action. The framework checks the request's origin and
    /// CSRF token before the action runs.
    pub fn action<F, Fut>(mut self, path: &str, f: F) -> Self
    where
        F: Fn(RequestContext<S>, Form) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Redirect, Error>> + Send + 'static,
    {
        self.actions.push((path.to_owned(), Arc::new(move |ctx, form| Box::pin(f(ctx, form)))));
        self
    }

    pub fn routes(&self) -> &[Route<S>] {
        &self.manifest.routes
    }

    /// A handle on the application state, e.g. for tests or background tasks.
    pub fn state(&self) -> Arc<S> {
        self.state.clone()
    }

    /// Renders every prerendered route with a request-free context.
    pub async fn prerender(&self) -> Result<Vec<(&'static str, String)>, Error> {
        let mut out = Vec::new();
        for r in self.manifest.routes.iter().filter(|r| r.prerender) {
            if !r.params.is_empty() {
                return Err(Error::Internal(format!("dynamic route {} cannot be prerendered", r.path)));
            }
            let ctx = RequestContext::for_build(self.state.clone());
            let page = (r.render)(&ctx, &RouteInput::default()).await?;
            out.push((r.path, page.html));
        }
        Ok(out)
    }

    /// The `__data.json` of every prerendered route that loads sources: the
    /// data its HTML was rendered from, keyed by the route's path.
    pub async fn prerender_data(&self) -> Result<Vec<(&'static str, String)>, Error> {
        let mut out = Vec::new();
        for r in self.manifest.routes.iter().filter(|r| r.prerender) {
            let Some(data) = r.data else { continue };
            let ctx = RequestContext::for_build(self.state.clone());
            out.push((r.path, data(&ctx, &RouteInput::default()).await?.value.to_string()));
        }
        Ok(out)
    }

    /// Writes prerendered routes and every asset to `dir`.
    pub async fn build(&self, dir: &Path) -> std::io::Result<BuildReport> {
        let mut files = Vec::new();
        let pages = self.prerender().await.map_err(std::io::Error::other)?;
        for (path, html) in pages {
            let rel = if path == "/" { "index.html".to_owned() } else { format!("{}/index.html", &path[1..]) };
            let file = dir.join(&rel);
            std::fs::create_dir_all(file.parent().unwrap())?;
            std::fs::write(&file, html)?;
            files.push(rel);
        }
        for (path, json) in self.prerender_data().await.map_err(std::io::Error::other)? {
            let rel = data_path(path)[1..].to_owned();
            let file = dir.join(&rel);
            std::fs::create_dir_all(file.parent().unwrap())?;
            std::fs::write(&file, json)?;
            files.push(rel);
        }
        for a in &self.manifest.assets {
            let rel = a.path.trim_start_matches('/');
            let file = dir.join(rel);
            std::fs::create_dir_all(file.parent().unwrap())?;
            std::fs::write(&file, a.body)?;
            files.push(rel.to_owned());
        }
        Ok(BuildReport { files })
    }

    /// Builds the router. Prerendered routes are rendered once, here.
    pub async fn into_router(self) -> Result<Router, Error> {
        let prerendered: HashMap<&str, String> = self.prerender().await?.into_iter().collect();
        let prerendered_data: HashMap<&str, String> = self.prerender_data().await?.into_iter().collect();
        let shared = Arc::new(Shared {
            state: self.state,
            sessions: self.sessions,
            secure_cookies: self.secure_cookies,
            login_path: self.login_path,
        });
        let mut router = Router::new();

        for route in self.manifest.routes {
            let path = route.path;
            let dynamic = !route.params.is_empty();
            if let Some(data) = route.data {
                let shared = shared.clone();
                let fixed = prerendered_data.get(path).cloned();
                router = router.route(
                    &data_path(path),
                    get(move |params: Params, headers: HeaderMap, RawQuery(query): RawQuery| async move {
                        let input = RouteInput { params: params.0, query: query_pairs(query.as_deref().unwrap_or("")) };
                        match &fixed {
                            // A prerendered page's data is fixed at build time,
                            // except for sources the browser asks for by name.
                            Some(json) if input.only().is_none() => static_json(json.clone()),
                            _ => data_endpoint(&shared, data, &input, &headers).await,
                        }
                    }),
                );
            }
            if let Some(html) = prerendered.get(path) {
                let html = html.clone();
                router = router.route(
                    path,
                    get(move || async move {
                        Response::builder()
                            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                            // In development a reload must show the new build.
                            .header(header::CACHE_CONTROL, if crate::dev::enabled() { "no-cache" } else { "public, max-age=300" })
                            .body(Body::from(html))
                            .unwrap()
                    }),
                );
                continue;
            }
            let shared = shared.clone();
            let render = route.render;
            router = router.route(
                path,
                get(move |params: Params, headers: HeaderMap, RawQuery(query): RawQuery| async move {
                    let ctx = shared.context(&headers);
                    let input = RouteInput { params: params.0, query: query_pairs(query.as_deref().unwrap_or("")) };
                    match render(&ctx, &input).await {
                        Ok(page) => html_response(page, &ctx),
                        Err(Error::Unauthorized) => {
                            let next = if dynamic { request_path(path, &input.params) } else { path.to_owned() };
                            redirect(&format!("{}?next={next}", shared.login_path), ctx.take_set_cookie())
                        }
                        Err(e) => error_page(&e),
                    }
                }),
            );
        }

        for (path, action) in self.actions {
            let shared = shared.clone();
            router = router.route(
                &path,
                post(move |headers: HeaderMap, axum::extract::Form(fields): axum::extract::Form<HashMap<String, String>>| {
                    let action = action.clone();
                    async move {
                        if !same_origin(&headers) {
                            return error_page(&Error::Forbidden);
                        }
                        let ctx = shared.context(&headers);
                        if !ctx.check_csrf(fields.get("_csrf").map(String::as_str)) {
                            return error_page(&Error::BadRequest("This form has expired. Reload the page and try again.".into()));
                        }
                        match action(ctx.clone(), Form(fields)).await {
                            Ok(Redirect(to)) => redirect(&to, ctx.take_set_cookie()),
                            Err(Error::Unauthorized) => redirect(&shared.login_path, ctx.take_set_cookie()),
                            Err(e) => error_page(&e),
                        }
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

        if crate::dev::enabled() {
            router = crate::dev::install(router);
        }
        Ok(router.fallback(|| async { error_page(&Error::NotFound) }))
    }
}

/// `GET {route}/__data.json`: the page's sources as JSON, projected to the
/// fields its templates read.
async fn data_endpoint<S>(shared: &Shared<S>, data: DataFn<S>, input: &RouteInput, headers: &HeaderMap) -> Response<Body> {
    // Browsers label cross-site requests; refuse them outright.
    if headers.get("sec-fetch-site").is_some_and(|v| v == "cross-site") {
        return json_error(&Error::Forbidden);
    }
    let ctx = shared.context(headers);
    let t0 = std::time::Instant::now();
    match data(&ctx, input).await {
        Ok(d) => {
            let body = d.value.to_string();
            let timing = format!("sources;dur={:.3}, render;dur={:.3}", d.sources_time.as_secs_f64() * 1000.0, t0.elapsed().saturating_sub(d.sources_time).as_secs_f64() * 1000.0);
            let mut res = Response::builder().header(header::CONTENT_TYPE, "application/json").header("server-timing", timing);
            // Page data exists to serve a session, so it is never stored by a shared cache.
            res = cache_headers(res, true);
            if let Some(c) = ctx.take_set_cookie() {
                res = res.header(header::SET_COOKIE, c);
            }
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

/// A route's parameters, in path order. Empty for a fixed route.
struct Params(Vec<(String, String)>);

impl<B: Send + Sync> axum::extract::FromRequestParts<B> for Params {
    type Rejection = Response<Body>;

    async fn from_request_parts(parts: &mut axum::http::request::Parts, state: &B) -> Result<Self, Self::Rejection> {
        use axum::extract::rejection::RawPathParamsRejection;
        match axum::extract::RawPathParams::from_request_parts(parts, state).await {
            // Values arrive percent-decoded.
            Ok(raw) => Ok(Params(raw.iter().map(|(k, v)| (k.to_owned(), v.to_owned())).collect())),
            Err(RawPathParamsRejection::InvalidUtf8InPathParam(_)) => Err(error_page(&Error::BadRequest("Invalid path.".into()))),
            Err(_) => Ok(Params(Vec::new())),
        }
    }
}

fn html_response<S>(page: Page, ctx: &RequestContext<S>) -> Response<Body> {
    let timing = format!("sources;dur={:.3}, render;dur={:.3}", page.sources_time.as_secs_f64() * 1000.0, page.render_time.as_secs_f64() * 1000.0);
    let mut res = Response::builder().header(header::CONTENT_TYPE, "text/html; charset=utf-8").header("server-timing", timing);
    res = cache_headers(res, ctx.is_personalised());
    if let Some(c) = ctx.take_set_cookie() {
        res = res.header(header::SET_COOKIE, c);
    }
    res.body(Body::from(page.html)).unwrap()
}

/// Replaces each `{name}` in an axum pattern with its captured segment, percent-encoded.
fn request_path(pattern: &str, params: &[(String, String)]) -> String {
    let mut out = pattern.to_owned();
    for (name, value) in params {
        out = out.replacen(&format!("{{{name}}}"), &encode_segment(value), 1);
    }
    out
}

fn encode_segment(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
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

fn redirect(to: &str, cookie: Option<String>) -> Response<Body> {
    let mut res = Response::builder()
        .status(StatusCode::SEE_OTHER)
        .header(header::LOCATION, HeaderValue::from_str(to).unwrap_or(HeaderValue::from_static("/")))
        .header(header::CACHE_CONTROL, "no-store");
    if let Some(c) = cookie {
        res = res.header(header::SET_COOKIE, c);
    }
    res.body(Body::empty()).unwrap()
}

fn error_page(e: &Error) -> Response<Body> {
    if matches!(e, Error::Upstream(_) | Error::Internal(_)) {
        eprintln!("perk: {e}");
    }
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
    out
}
