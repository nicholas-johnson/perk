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
use crate::data::{Client, Data, RouteInput};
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
    pub params: &'static [&'static str],
    pub document: &'static str,
}

/// `__data.json` for a route that has a native screen and no web page.
pub struct NativeData<S> {
    pub path: &'static str,
    pub params: &'static [&'static str],
    pub data: DataFn<S>,
}

pub struct Asset {
    pub path: &'static str,
    pub content_type: &'static str,
    pub body: &'static str,
}

/// A file from the app's `public/` directory, served and written as it is.
pub struct PublicFile {
    pub path: &'static str,
    pub content_type: &'static str,
    pub body: &'static [u8],
    /// A strong validator: a hash of the body.
    pub etag: &'static str,
}

/// Everything the compiler generated for an application.
pub struct Manifest<S> {
    pub routes: Vec<Route<S>>,
    pub assets: Vec<Asset>,
    /// Files from `public/`.
    pub public: Vec<PublicFile>,
    /// Phone screens, including those that share a path with a web page.
    /// HTML routes stay in [`Self::routes`].
    pub screens: Vec<Screen>,
    /// Data endpoints for screens that have no web page.
    pub native_data: Vec<NativeData<S>>,
    /// `src/routes/404.perk`, rendered once and served for every page not found.
    pub not_found: Option<RenderFn<S>>,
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
    entries: Vec<(&'static str, EntriesFn<S>)>,
    files: Vec<FileRoute<S>>,
    allow_broken_links: bool,
    /// `[build] base`. `None` leaves root paths. `Some("")` writes relative
    /// URLs. `Some("/docs")` prefixes them. Applied by [`App::build`] only.
    base: Option<String>,
}

#[cfg(test)]
#[path = "app_config_tests.rs"]
mod config_tests;

#[derive(Default)]
struct SetByCode {
    secure_cookies: bool,
    login_path: bool,
    sessions: bool,
    base: bool,
}

struct Shared<S> {
    state: Arc<S>,
    sessions: SessionStore,
    secure_cookies: bool,
    login_path: String,
    not_found: Option<String>,
}

impl<S> Shared<S> {
    /// An error page; `404.perk` for a page not found, when the app has one.
    fn error(&self, e: &Error) -> Response<Body> {
        match (&self.not_found, e) {
            (Some(html), Error::NotFound) => Response::builder()
                .status(StatusCode::NOT_FOUND)
                .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                .header(header::CACHE_CONTROL, "no-cache")
                .body(Body::from(html.clone()))
                .unwrap(),
            _ => error_page(e),
        }
    }
}

impl<S> Shared<S> {
    fn context(&self, headers: &HeaderMap) -> RequestContext<S> {
        let cookie = headers.get(header::COOKIE).and_then(|v| v.to_str().ok());
        let bearer = bearer_token(headers);
        RequestContext::new(self.state.clone(), self.sessions.clone(), cookie, bearer.as_deref(), self.secure_cookies)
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
            entries: Vec::new(),
            files: Vec::new(),
            allow_broken_links: false,
            base: None,
        }
    }

    /// Applies `perk.toml`: `[server]` and `[sessions]` for the running app,
    /// and `[build] base` for [`App::build`]. Usually from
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
        // Under `perk dev` the dev session file stays in charge.
        if !self.set_by_code.base {
            self.base = config.build.base.clone();
        }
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
                Some(_) => match f(self.state.clone()).await {
                    Ok(list) => {
                        for params in list {
                            match crate::site::fill(pattern, &params) {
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
        for (path, _) in &self.actions {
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
    pub async fn into_router(self) -> Result<Router, Error> {
        let site = self.prerender().await?;
        for b in &site.broken_links {
            eprintln!("perk: warning: {b}");
        }
        let pages: HashMap<String, String> = site.pages.into_iter().collect();
        let page_data: HashMap<String, String> = site.data.into_iter().collect();
        let pages = Arc::new(pages);
        let page_data = Arc::new(page_data);
        let shared = Arc::new(Shared {
            state: self.state,
            sessions: self.sessions,
            secure_cookies: self.secure_cookies,
            login_path: self.login_path,
            not_found: site.not_found,
        });
        let mut router = Router::new();

        for route in self.manifest.routes {
            let path = route.path;
            let dynamic = !route.params.is_empty();
            let prerendered = route.prerender;
            if route.data.is_some() || route.native_data.is_some() {
                let web = route.data;
                let native = route.native_data;
                let shared = shared.clone();
                let page_data = page_data.clone();
                router = router.route(
                    &data_path(path),
                    get(move |params: Params, headers: HeaderMap, RawQuery(query): RawQuery| async move {
                        let input = RouteInput { params: params.0, query: query_pairs(query.as_deref().unwrap_or("")) };
                        serve_data(&shared, path, prerendered, web, native, &page_data, &input, &headers).await
                    }),
                );
            }
            let shared = shared.clone();
            let pages = pages.clone();
            let render = route.render;
            router = router.route(
                path,
                get(move |params: Params, headers: HeaderMap, RawQuery(query): RawQuery| async move {
                    if prerendered {
                        let url = if dynamic { request_path(path, &params.0) } else { path.to_owned() };
                        if let Some(html) = pages.get(&url) {
                            return static_html(html.clone());
                        }
                    }
                    let ctx = shared.context(&headers);
                    let input = RouteInput { params: params.0, query: query_pairs(query.as_deref().unwrap_or("")) };
                    match render(&ctx, &input).await {
                        Ok(page) => html_response(page, &ctx),
                        Err(Error::Unauthorized) => {
                            let next = if dynamic { request_path(path, &input.params) } else { path.to_owned() };
                            redirect(&format!("{}?next={next}", shared.login_path), ctx.take_set_cookie())
                        }
                        Err(e) => shared.error(&e),
                    }
                }),
            );
        }

        for native in self.manifest.native_data {
            let path = native.path;
            let data = native.data;
            let shared = shared.clone();
            let page_data = page_data.clone();
            router = router.route(
                &data_path(path),
                get(move |params: Params, headers: HeaderMap, RawQuery(query): RawQuery| async move {
                    let input = RouteInput { params: params.0, query: query_pairs(query.as_deref().unwrap_or("")) };
                    serve_data(&shared, path, false, None, Some(data), &page_data, &input, &headers).await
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
                        // The phone names itself with `Perk-Client: native` and
                        // authenticates with a bearer token. The token is not
                        // attached to cross-site requests the way a cookie is,
                        // so the form's origin check and CSRF token do not apply.
                        // A browser form is unchanged: 303, cookie, CSRF.
                        let native = is_native_client(&headers);
                        if !native && !same_origin(&headers) {
                            return error_page(&Error::Forbidden);
                        }
                        let ctx = shared.context(&headers);
                        if !native && !ctx.check_csrf(fields.get("_csrf").map(String::as_str)) {
                            return error_page(&Error::BadRequest("This form has expired. Reload the page and try again.".into()));
                        }
                        match action(ctx.clone(), Form(fields)).await {
                            Ok(Redirect(to)) if native => native_result(&to, ctx.session_id(), ctx.take_set_cookie()),
                            Ok(Redirect(to)) => redirect(&to, ctx.take_set_cookie()),
                            Err(e) if native => json_error(&e),
                            Err(Error::Unauthorized) => redirect(&shared.login_path, ctx.take_set_cookie()),
                            Err(e) => shared.error(&e),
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
                get(move |headers: HeaderMap| async move {
                    let ctx = shared.context(&headers);
                    match func(FileContext { ctx: ctx.clone(), pages: page_urls }).await {
                        Ok(body) => {
                            let mut res = Response::builder().header(header::CONTENT_TYPE, ct);
                            res = cache_headers(res, ctx.is_personalised());
                            if let Some(c) = ctx.take_set_cookie() {
                                res = res.header(header::SET_COOKIE, c);
                            }
                            res.body(Body::from(body)).unwrap()
                        }
                        Err(e) => shared.error(&e),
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
                        // Not content-hashed, so a browser checks back hourly.
                        .header(header::CACHE_CONTROL, if crate::dev::enabled() { "no-cache" } else { "public, max-age=3600" })
                        .header(header::ETAG, &etag);
                    if headers.get(header::IF_NONE_MATCH).is_some_and(|v| v.as_bytes() == etag.as_bytes()) {
                        return res.status(StatusCode::NOT_MODIFIED).body(Body::empty()).unwrap();
                    }
                    res.body(Body::from(file.body)).unwrap()
                }),
            );
        }

        if crate::dev::enabled() {
            router = crate::dev::install(router);
        }
        let fallback = shared.clone();
        Ok(router.fallback(move |uri: axum::http::Uri| async move {
            // `/docs/caching/` is the page at `/docs/caching`, as on a static host.
            let path = uri.path();
            if path.len() > 1 && path.ends_with('/') {
                let mut to = path.trim_end_matches('/').to_owned();
                if to.is_empty() {
                    to.push('/');
                }
                if let Some(q) = uri.query() {
                    to = format!("{to}?{q}");
                }
                return Response::builder().status(StatusCode::PERMANENT_REDIRECT).header(header::LOCATION, HeaderValue::from_str(&to).unwrap_or(HeaderValue::from_static("/"))).body(Body::empty()).unwrap();
            }
            fallback.error(&Error::NotFound)
        }))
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
async fn serve_data<S>(
    shared: &Shared<S>,
    path: &str,
    prerendered: bool,
    web: Option<DataFn<S>>,
    native: Option<DataFn<S>>,
    page_data: &HashMap<String, String>,
    input: &RouteInput,
    headers: &HeaderMap,
) -> Response<Body> {
    let client = match input.client() {
        Ok(client) => client,
        Err(e) => return json_error(&e),
    };
    let data = match client {
        Client::Web => web,
        Client::Native => native,
    };
    let Some(data) = data else {
        let msg = match client {
            Client::Web => "this route has no web view",
            Client::Native => "this route has no native view",
        };
        return json_error(&Error::BadRequest(msg.into()));
    };
    // A prerendered page's web data is fixed at build time, except for
    // sources the browser asks for by name. The phone screen is never that file.
    if client == Client::Web && prerendered && input.only().is_none() {
        if let Some(json) = page_data.get(&data_path(&request_path(path, &input.params))) {
            return static_json(json.clone());
        }
    }
    data_endpoint(shared, data, input, headers).await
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

use crate::site::encode_segment;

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

/// `Perk-Client: native`. The phone posts the same form body as the browser
/// and gets `{redirect, token}` instead of a 303.
fn is_native_client(headers: &HeaderMap) -> bool {
    headers.get("perk-client").and_then(|v| v.to_str().ok()).is_some_and(|v| v.eq_ignore_ascii_case("native"))
}

fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let id = value.strip_prefix("Bearer ").or_else(|| value.strip_prefix("bearer "))?.trim();
    if id.is_empty() { None } else { Some(id.to_owned()) }
}

fn native_result(to: &str, token: Option<String>, cookie: Option<String>) -> Response<Body> {
    let body = serde_json::json!({ "redirect": to, "token": token }).to_string();
    let mut res = Response::builder().status(StatusCode::OK).header(header::CONTENT_TYPE, "application/json").header(header::CACHE_CONTROL, "no-store");
    if let Some(c) = cookie {
        res = res.header(header::SET_COOKIE, c);
    }
    res.body(Body::from(body)).unwrap()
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
