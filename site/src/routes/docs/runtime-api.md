---
title: Runtime API
description: Every public item in the perk crate, with signatures, behaviour and examples.
section: Reference
order: 602
---

The `perk` crate is what your application and the generated code run against. It is small: one application builder, a request context, an error type, a handful of plain structs, two security helpers, and the `js` module that gives the Rust renderer JavaScript's value rules.

```toml
[dependencies]
perk = "0.23"
```

Everything below is exported from the crate root unless it says `perk::js`.

## App

`App<S>` turns the compiled [manifest](#compiled-output-types) and your application state into an axum `Router`. `S` is your state type, normally `crate::AppState`. All methods are available when `S: Send + Sync + 'static`.

| Method | Signature | What it does |
|---|---|---|
| `new` | `fn new(manifest: Manifest<S>, state: S) -> Self` | Creates the app with an empty in-memory session store, `Secure` cookies on, and `/login` as the login path. |
| `guard` | `fn guard(self, pattern: &str, check: F) -> Self` | Checks access before loading a [matched page or screen](#route-guards-and-middleware). |
| `route_middleware` | `fn route_middleware(self, pattern: &str, run: F) -> Self` | Runs a pre-load function in the same chain as guards. |
| `request_extension` | `fn request_extension<T>(self) -> Self` | Registers a private [Axum request extension](#typed-request-extensions). |
| `public_request_extension` | `fn public_request_extension<T>(self) -> Self` | Registers a value safe for shared caches. |
| `secure_cookies` | `fn secure_cookies(self, on: bool) -> Self` | Whether the session cookie carries `Secure`. Default `true`. Turn it off only for plain-HTTP local development. |
| `login_path` | `fn login_path(self, path: impl Into<String>) -> Self` | Where to send a visitor when something returns `Error::Unauthorized`. Default `/login`. |
| `upload_limit` | `fn upload_limit(self, bytes: usize) -> Self` | Maximum form body, text and files together, in bytes. Default 8 MiB. `[server] upload_limit` sets the same number; this call wins. A `command` body stays at 1 MiB. |
| `session_store` | `fn session_store(self, store: SessionStore) -> Self` | Replaces the in-memory store. Under `perk dev`, the dev session file is left in place. |
| `stream_upload` | `fn stream_upload<F, Fut>(self, path: &str, f: F) -> Self` | Registers a [native streaming picker](/docs/native-screens/#streaming-uploads) POST. The handler receives `RequestContext<S>` and `axum::extract::Multipart`. Iterate `next_field().await` and `field.chunk().await`. Check permissions, byte counts and content before committing. Return `Ok(())` for an uploaded acknowledgement or a Perk error. |
| `command` | `fn command<F, Fut>(self, path: &str, f: F) -> Self` | Registers a same-origin JSON POST. Send `Content-Type: application/json`. Other content types return 400. See [Typed remote operations](/docs/data-sources/#typed-remote-operations). |
| `upload_command` | `fn upload_command<F, Fut>(self, path: &str, f: F) -> Self` | Registers a native multipart POST for [`$upload`](/docs/native-screens/#staged-files). The handler receives `RequestContext<S>` and `Form`, and returns JSON like `command`. The body uses `upload_limit`. Browser posts without `Perk-Client: native` receive 403. |
| `action` | `fn action<F, Fut, R>(self, path: &str, f: F) -> Self` | Registers a `POST` form action. `F: Fn(RequestContext<S>, Form) -> Fut`, `Fut: Future<Output = R> + Send`. Return `Result<Redirect, Error>` or `Result<Outcome, Error>`. |
| `routes` | `fn routes(&self) -> &[Route<S>]` | The compiled HTML routes, for reporting or tests. Phone screens live on the manifest, not in this list. |
| `state` | `fn state(&self) -> Arc<S>` | A handle on the shared state, for example to read counters in tests. |
| `entries` | `fn entries<P: RouteParams, F, Fut>(self, f: F) -> Self` | Lists a prerendered dynamic route's pages. `P` is the route's generated `Params`; `F: Fn(Arc<S>) -> Fut`, `Fut: Future<Output = Result<Vec<P>, Error>>`. See [Dynamic routes](/docs/prerendering/#dynamic-routes). |
| `file` | `fn file<F, Fut, B>(self, path: &str, content_type: &str, f: F) -> Self` | A `GET` route that returns bytes, rendered per request. `F: Fn(FileContext<S>) -> Fut`, `Fut: Future<Output = Result<B, Error>>`, `B: Into<Vec<u8>>`. |
| `prerendered_file` | same as `file` | A file route rendered once, after the pages, and written by `build`. For sitemaps, feeds and search indexes. See [Files that are not pages](/docs/prerendering/#files-that-are-not-pages). |
| `allow_broken_links` | `fn allow_broken_links(self, on: bool) -> Self` | Lets `build` finish when prerendered pages have [broken links](/docs/prerendering/#links-are-checked). They are still reported. |
| `prerender` | `async fn prerender(&self) -> Result<Prerendered, Error>` | Renders every prerendered page (crawling dynamic routes from their entries and links), their `__data.json`, prerendered file routes and `404.perk`, with a request-free context. Fails on a render error, a missing entry, or a prerendered dynamic route with no pages; broken links are returned in `Prerendered::broken_links`. |
| `build` | `async fn build(&self, dir: &Path) -> std::io::Result<BuildReport>` | Writes prerendered pages as `index.html` files, their `__data.json` files (not for a static site), prerendered file routes, `404.html`, `public/` and every asset into `dir`. Fails on broken links unless allowed, and on anything a [static site](/docs/prerendering/#a-static-site) cannot have. `[build] base` rewrites root paths in the HTML; see [Deployment](/docs/deployment/#optional-export-static-files). |
| `base` | `fn base(self, base: impl Into<String>) -> Self` | Sets `[build] base` for `build`. `""` writes relative URLs. `"/docs"` prefixes root paths. Wins over `configure`. |
| `into_router` | `async fn into_router(self) -> Result<axum::Router, Error>` | Prerenders, then builds the router. Fails if prerendering fails; prints broken links as warnings. |

```rust
pub fn app() -> perk::App<AppState> {
    perk::App::new(generated::manifest(), AppState::new())
        .secure_cookies(true)
        .action("/account/profile", actions::update_profile)
        .action("/logout", actions::logout)
}
```

### Route guards and middleware

Register checks on the page pattern. Perk runs them before the layout and page sources for HTML, targeted data refreshes and native data requests. The guard and the loaders share one [request context](#typed-request-extensions).

```rust
use perk::{Error, Guard, MatchedRoute, RequestContext};

async fn require_owner(
    ctx: &RequestContext<AppState>,
    route: &MatchedRoute<'_>,
) -> Result<Guard, Error> {
    let viewer = ctx.extension::<Viewer>()?;
    match viewer.handle.as_deref() {
        None => Ok(route.redirect_with_next("/auth/login")),
        Some(handle) if handle == route.param("handle") => Ok(Guard::Allow),
        Some(_) => Ok(Guard::NotFound),
    }
}

let app = app.request_extension::<Viewer>()
    .guard("/u/[handle]/dashboard/**", require_owner)
    .guard("/u/[handle]/settings/**", require_owner);
```

Use the page’s public pattern with its parameter names and matchers, such as `/books/[id=int]`. The compiled spelling `/books/{id=int}` also works. A final `/**` covers the base and descendants at segment boundaries. The pattern selects compiled routes, so a literal `/u/ada` cannot select one value of `/u/[handle]`. Test the decoded value in the guard. Use `/**` for all pages and screens. An unmatched registration or one covering a prerendered page fails before prerendering begins.

Parent checks run first, followed by more specific checks. At the same path, subtree checks run before exact checks. Ties keep registration order. Use `app.route_middleware("/u/**", audit)` for an async function with the same arguments returning `Result<(), Error>`. Returning `Ok(())` continues the chain. An error stops it. This middleware runs before loading and has no response hook.

- `route.pattern` identifies the selected page or screen. `route.path` is the requested page path without the data suffix or trailing slash. `route.input` holds decoded parameters and query pairs.
- `route.layouts` lists layout files from outermost to innermost after layout resets. `route.data_path()` gives the data endpoint when present. `route.kind` is `RouteKind::Html`, `WebData` or `NativeData`.
- `Guard::Allow` continues. `Guard::Forbidden` returns 403 and `Guard::NotFound` conceals the page with 404. `Guard::redirect("/login")` returns 303. `route.redirect_with_next("/login")` adds an encoded page destination, keeping repeated query values and dropping reserved `__` options. Validate the return destination again when processing login.

A failed form submission runs the destination page’s checks before redisplaying the form. Actions, commands, raw endpoints, files, downloads and sockets need their own authorisation. Keep resource-level permission checks in application services.

The compiler supplies `layouts` on `Route` and `Screen`. When upgrading a hand-written manifest, add `layouts: &[]` for a view without layouts.

### What `into_router` serves

| Path | Method | Behaviour |
|---|---|---|
| A prerendered route | `GET` | HTML rendered once at startup. `Cache-Control: public, max-age=300`. On a dynamic route, values that were not prerendered render per request. |
| Any other route | `GET` | Renders per request. Adds `Server-Timing: sources;dur=…, render;dur=…`. `Cache-Control: private, no-store` plus `Vary: Cookie` if the render read the session, otherwise `no-cache`. `Error::Unauthorized` becomes a 303 to `{login_path}?next={route}`. |
| `{route}/__data.json` | `GET` | For each web route that loads a source, and for each phone-only screen that loads one. `?__client=web` (the default) uses the web view's projection. `?__client=native` uses the screen's. An unknown client, or a client the route has no view for, is `400`. Runs that view's server sources, or those named by `?__only=a,b`. Always `private, no-store` with `Vary: Cookie` and `Server-Timing`, except a prerendered web route's static file without `__only` (`public, max-age=300`). The static file is the web shape. Requests with `Sec-Fetch-Site: cross-site` get 403. Errors are JSON `{"error": "…"}` with the error's status. See [The data endpoint](/docs/data-sources/#the-data-endpoint). |
| Each action path | `POST` | For a browser form: checks origin (403), then the `_csrf` field (400, "This form has expired. Reload the page and try again."), then runs the action. `Ok(Redirect)` becomes a 303; `Error::Unauthorized` redirects to `login_path`. An [enhanced form](/docs/form-actions/#progressive-enhancement) keeps the browser checks and receives a typed JSON result. A post with `Perk-Client: native` skips the origin and CSRF checks and returns `200` JSON `{"redirect","token"}`. Its errors are JSON, including `401`. See [Native screens](/docs/native-screens/#the-same-session). |
| Each `upload_command` path | `POST` | Native multipart for `$upload`. Requires `Perk-Client: native`. Returns the handler JSON, or a JSON error. See [Staged files](/docs/native-screens/#staged-files). |
| `/_perk/assets/…` | `GET` | Content-hashed JS and CSS. `Cache-Control: public, max-age=31536000, immutable`. |
| Each file in `public/` | `GET` | The file as it is. `Cache-Control: public, max-age=3600`, an `ETag`, and `304` for a matching `If-None-Match`. |
| Each file route | `GET` | A prerendered one: the stored bytes, `public, max-age=300`. Otherwise rendered per request, cached like a page. |
| A path ending in `/` | `GET` | `308` to the same path without it, keeping the query string. |
| Anything else | | `404.perk` with status 404, or a minimal 404 page. |

Error pages are small HTML documents showing the status code and [`public_message`](#error). `Upstream` and `Internal` errors are also printed to stderr with their details. See [Errors](/docs/errors/), [Caching](/docs/caching/) and [Security](/docs/security/).

## RequestContext

`RequestContext<S>` is passed to resolvers (`&RequestContext<S>`), page renderers and actions (by value). It dereferences to your state, so `ctx.accounts_service` reaches a field of `S`. Cloning is cheap: it is an `Arc`. You cannot construct one yourself; the router and the build create them.

| Method | Signature | What it does |
|---|---|---|
| `user` | `fn user(&self) -> Option<User>` | The signed-in user, if any. Marks the response as personalised. |
| `require_profile` | `fn require_profile(&self, session_key: &str) -> Result<String, Error>` | Requires a native bearer session and compares `Perk-Expected-Profile` with the current session value. Missing or mismatched expectations return `Forbidden`. [Check resource access separately](/docs/native-screens/#profiles-commands-and-refresh). |
| `require_user` | `fn require_user(&self) -> Result<User, Error>` | The user, or `Error::Unauthorized`. During a prerender it returns `Error::Internal` instead, explaining that a prerendered route read the session. |
| `csrf_token` | `fn csrf_token(&self) -> String` | The session's CSRF token. Creates an anonymous session (and sets its cookie) if there is none. Marks the response as personalised. Generated code calls this for every `<form method="post">`. |
| `login` | `fn login(&self, user_id: impl Into<String>)` | Signs a user in. Destroys the old session and issues a new id, so a planted session id is useless. |
| `session_id` | `fn session_id(&self) -> Option<String>` | The current session id, after `login` has rotated it. A phone client stores this and sends `Authorization: Bearer`. |
| `logout` | `fn logout(&self)` | Destroys the session and expires the cookie. |
| `extension` | `fn extension<T>(&self) -> Result<&T, Error>` | Borrows a registered value from request middleware. |
| `is_personalised` | `fn is_personalised(&self) -> bool` | True after a session read, installation ID read or private extension lookup. Affects cache headers. |

```rust
type Ctx = perk::RequestContext<crate::AppState>;

pub async fn account(ctx: &Ctx) -> Result<AccountView, Error> {
    let user = ctx.require_user()?;
    let record = ctx.accounts_service.get(&user.id).await?;
    Ok(AccountView { display_name: record.display_name })
}
```

### Typed request extensions

If your application already authenticates requests in Axum middleware, register the types that Perk handlers may read. For example, the middleware can look up the viewer and public site once and insert them before calling `next.run(request)`.

```rust
let router = app
    .request_extension::<Viewer>()
    .public_request_extension::<Site>()
    .into_router().await?
    .layer(axum::middleware::from_fn(identify));
```

Inside `identify`, insert the values with `request.extensions_mut().insert(viewer)` and `request.extensions_mut().insert(site)`. Each registered type must implement `Clone + Send + Sync + 'static`. Perk clones each registered value once into the request context. Clones of the context share those values. For large values, insert, register and read the same `Arc<T>` type.

```rust
pub async fn greeting(ctx: &Ctx) -> Result<String, perk::Error> {
    let site = ctx.extension::<Site>()?;
    let viewer = ctx.extension::<Viewer>()?;
    Ok(format!("Welcome to {}, {}", site.name, viewer.display_name))
}
```

Reading a private extension marks HTML and dynamic file responses `private, no-store`, even if the lookup fails. Attaching a viewer alone leaves the page’s cache policy unchanged. Dynamic data responses already use `private, no-store`. Only use public registration when all visitors to a URL can share the result. A private registration takes precedence if both are present.

An unregistered type, a missing middleware value or a lookup during prerendering returns `Error::Internal`. For anonymous visitors, insert an explicit guest value. Middleware remains responsible for validating credentials, including bearer tokens on native requests.

### User

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub id: String,
}
```

The id is whatever string you passed to `login`.

## Error

Every resolver, renderer and action returns `Result<_, perk::Error>`. Each variant maps to a status code and a message that is safe to show a visitor.

| Variant | `status()` | `public_message()` |
|---|---|---|
| `Unauthorized` | 401 | Please sign in. |
| `Forbidden` | 403 | You don't have access to this. |
| `NotFound` | 404 | Not found. |
| `BadRequest(String)` | 400 | The string you supplied. |
| `Upstream(String)` | 502 | A service this page depends on is unavailable. Please try again. |
| `Internal(String)` | 500 | Something went wrong. |

| Item | Signature | Notes |
|---|---|---|
| `internal` | `fn internal(e: impl Display) -> Error` | Shorthand for `Error::Internal(e.to_string())`. |
| `status` | `fn status(&self) -> u16` | As above. |
| `public_message` | `fn public_message(&self) -> &str` | As above. Internal details never reach the response. |
| `Display` | | `upstream error: …` and `internal error: …` include the detail; other variants print their public message. |
| `From<serde_json::Error>` | | Becomes `Internal`, so `?` works on serialisation. |

`Error` also implements `std::error::Error`, `Debug`, `Clone`, `PartialEq` and `Eq`.

```rust
return Err(Error::BadRequest("Display name must be 1 to 60 characters.".into()));
```

## Form and Redirect

```rust
#[derive(Debug, Default, Clone)]
pub struct Form(pub HashMap<String, String>);

impl Form {
    pub fn get(&self, name: &str) -> Option<&str>;
}

pub struct Redirect(pub String);

impl Redirect {
    pub fn to(path: impl Into<String>) -> Self;
}
```

`Form` holds the URL-encoded body of a `POST`, including the `_csrf` field. `Redirect` becomes a `303 See Other` with `Cache-Control: no-store`. A path that is not a valid header value redirects to `/`. See [Form actions](/docs/form-actions/).

## Compiled output types

The generated `manifest()` function builds these. You normally only pass a `Manifest` to `App::new` and read `Route` fields for reporting.

```rust
pub struct Manifest<S> {
    pub routes: Vec<Route<S>>,
    pub assets: Vec<Asset>,
    /// Files from `public/`.
    pub public: Vec<PublicFile>,
    /// Every `.native.perk` screen, including those that share a path with a web page.
    pub screens: Vec<Screen>,
    /// `__data.json` for a screen that has no web page.
    pub native_data: Vec<NativeData<S>>,
    /// `src/routes/404.perk`, if the app has one.
    pub not_found: Option<RenderFn<S>>,
    pub error_page: Option<RenderFn<S>>,
    /// `src/routes/404.native.perk`, the phone's not-found screen, as JSON.
    pub native_not_found: Option<&'static str>,
    /// `[build] output = "static"`.
    pub static_output: bool,
}

pub struct Route<S> {
    pub path: &'static str,
    /// Layout files relative to the routes directory, outermost first.
    pub layouts: &'static [&'static str],
    /// Dynamic names in path order. A matched path can contain `{id=int}`.
    pub params: &'static [&'static str],
    pub optional: &'static [&'static str],
    pub prerender: bool,
    pub trailing_slash: &'static str,
    pub error_pages: Vec<RenderFn<S>>,
    pub render: RenderFn<S>,
    /// The web page's `__data.json`, when it loads any source. `?__client=web` uses this.
    pub data: Option<DataFn<S>>,
    /// The phone screen's `__data.json`, when this path also has a `.native.perk` that loads a source.
    pub native_data: Option<DataFn<S>>,
    /// Runtime plus page module, uncompressed bytes. 0 for a page with no module.
    pub js_bytes: usize,
    pub css_bytes: usize,
}

pub struct Screen {
    pub path: &'static str,
    /// Layout files relative to the routes directory, outermost first.
    pub layouts: &'static [&'static str],
    pub params: &'static [&'static str],
    pub optional: &'static [&'static str],
    /// Widget tree, initial state and style, as JSON. Not HTML.
    pub document: &'static str,
}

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

pub struct Page {
    pub stream: Option<perk::HtmlStream>,
    pub html: String,
    /// Wall time spent waiting on resolvers.
    pub sources_time: Duration,
    /// Time spent producing HTML once the data was available.
    pub render_time: Duration,
}

pub struct BuildReport {
    /// Paths written, relative to the build directory.
    pub files: Vec<String>,
}

pub type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
pub type RenderFn<S> = for<'a> fn(&'a RequestContext<S>, &'a RouteInput) -> BoxFut<'a, Result<Page, Error>>;
pub type DataFn<S> = for<'a> fn(&'a RequestContext<S>, &'a RouteInput) -> BoxFut<'a, Result<Data, Error>>;

/// What a request gives a page's sources. Both are percent-decoded.
pub struct RouteInput {
    pub params: Vec<(String, String)>,
    pub query: Vec<(String, String)>,
}

/// What `data` returns: `{"s": {source: data}}` and the time spent in resolvers.
pub struct Data {
    pub value: serde_json::Value,
    pub sources_time: Duration,
}
```

[Generated code](/docs/generated-code/) shows a real manifest.

## Data layer

Generated code uses these to load sources and to shape what leaves the server. You rarely call them yourself.

| Item | What it does |
|---|---|
| `RouteInput::param(name)` | A route parameter's value, or `""`. |
| `RouteInput::only()` | The source names in `?__only=a,b`, if present. |
| `RouteInput::client()` | `Ok(Client::Web)` when `__client` is absent or `web`, `Ok(Client::Native)` for `native`, or `Error::BadRequest` for any other value. |
| `RouteInput::args()` | The starting `Args`: the query string minus `__` keys, with route parameters laid over it. |
| `Args::set(name, value)` | Sets an argument, replacing the request's; `None` removes it. Used for the page's fixed `args`. |
| `Args::set_default(name, value)` | Sets an argument only if the request did not send it. Used for `$state` args. |
| `Args::parse::<A>(source)` | Deserializes into `A` as a query string would; a failure is `Error::BadRequest`. |
| `resolve(f, name, ctx, args)` | Calls a resolver with or without an args struct (the `Resolver` trait). |
| `Shape` | Which fields of a view a page reads: `Whole`, or `Fields(&[(template_name, snake_name, Shape)])`. |
| `project(&value, &shape)` | Keeps the parts of a serialized view that `shape` names, under the template's names. Values kept whole get camelCase keys. |
| `arg_value(&val)` | JavaScript `String(v)` for an argument, or `None` for `null`/`undefined`. |
| `data_path(route)` | `/blog/{slug}` → `/blog/{slug}/__data.json`. |

## document

```rust
pub fn document(title: &str, css: &[&str], body: &str, payload: Option<&str>, js: Option<&str>) -> String
```

Wraps a rendered body in the HTML document with only a title in its head. Generated code calls `document_with` instead:

```rust
pub fn document_with(head: &Head, css: &[&str], body: &str, payload: Option<&str>, js: Option<&str>) -> String
```

It writes the doctype, `<html>` with the attributes the page set (`lang="en"` by default), charset and viewport meta tags, the title, every tag the page's [`<head>` blocks](/docs/pages-and-routes/#the-document-head) kept, the stylesheet links and a `modulepreload` link, then `<body>` with its attributes, the body, the [handoff payload](/docs/handoff-payload/) in `<script type="application/json" id="perk-payload">`, and the module `<script>`.

`Head` collects head tags while a page renders. Each tag comes with the layer of the file that wrote it (0 for the outermost layout), and tags with the same key keep the innermost one. Generated code calls `Head::push`, `Head::title`, `Head::html_attr` and `Head::body_attr`; `Head::title_html` returns the resolved title.

## Static output types

| Item | What it is |
|---|---|
| `RouteParams` | Implemented by each page's generated `Params`: `const PATTERN: &str` (such as `/blog/{slug}`) and `fn pairs(&self)`. |
| `FileContext<S>` | What a file route's function gets: `ctx` (the request context, or a request-free one at build time), `pages()` (every prerendered page's URL, sorted) and `state()`. |
| `Prerendered` | What `App::prerender` returns: `pages` and `data` as `(url, body)`, `files` as `(path, content type, bytes)`, `not_found`, and `broken_links`. |
| `BuildReport` | What `App::build` returns: `files` written (relative paths) and `broken_links` it allowed. |
| `PublicFile` | One file from `public/` in the manifest: `path`, `content_type`, `body` and `etag`. |

## Sessions and secrets

```rust
#[derive(Clone)]
pub struct SessionStore { /* map, optionally backed by a file */ }

impl Default for SessionStore { /* 12 hour idle timeout, in memory */ }

impl SessionStore {
    pub fn new(idle_timeout: Duration) -> Self;
    pub fn persistent(path: impl Into<PathBuf>) -> Self;
    pub fn load(&self, id: &str) -> Option<SessionData>;
    pub fn create(&self, user_id: Option<String>) -> (String, SessionData);
    pub fn destroy(&self, id: &str);
}

pub fn random_token() -> String;
pub fn constant_time_eq(a: &str, b: &str) -> bool;
```

`SessionStore` is the map `App` uses. `load` refreshes the idle timer and drops a session that has expired. `new` keeps the map in memory. `persistent` loads a JSON file and writes it back when a session is created, used, or destroyed, so a new process that opens the same path keeps the session. Pass it with `App::session_store`. `persistent` uses the 12-hour timeout. One process only: do not point two processes at the file. See [Sessions](/docs/sessions/).

`random_token` returns 256 bits from the operating system's random source as 64 hex characters. Session ids and CSRF tokens use it. `constant_time_eq` compares two strings without stopping at the first difference (it does return early when the lengths differ). Use it whenever you compare a secret.

## The js module

`perk::js` holds the JavaScript value semantics the server renderer uses. Generated code calls it for every interpolation, attribute and condition. [JS value semantics](/docs/js-value-semantics/) explains the rules in depth.

| Item | Signature | Purpose |
|---|---|---|
| `Val<'a>` | `enum { Undefined, Null, Bool(bool), Num(f64), Str(Cow<'a, str>), List(Vec<Val<'a>>), Obj(Vec<(Cow<'a, str>, Val<'a>)>) }` | A JavaScript primitive, list, or object. |
| `Val::str` | `fn str(s: &'a str) -> Val<'a>` | Borrowed string value. |
| `Val::from_len` | `fn from_len(n: usize) -> Val<'static>` | A length as a number. |
| `Val::truthy` | `fn truthy(&self) -> bool` | JavaScript `Boolean(v)`. |
| `Val::to_number` | `fn to_number(&self) -> f64` | JavaScript `Number(v)`. Lists and objects are NaN. |
| `Val::to_text` | `fn to_text(&self) -> Cow<'_, str>` | Interpolated text. `null` and `undefined` are empty, lists join with a comma, and objects are `[object Object]`. |
| `ToJs` | `trait ToJs { fn to_js(&self) -> Val<'_>; }` | Implemented for `str`, `String`, `bool`, all integer and float types, `Option<T>`, `&T`, `Box<T>` and `Val`. |
| `JsLength` | `trait JsLength { fn js_length(&self) -> usize; }` | `str` and `String` count UTF-16 units; `Vec<T>` and `[T]` count elements. |
| `length` | `fn length<T: JsLength + ?Sized>(v: &T) -> Val<'static>` | `.length`. |
| `strict_eq` | `fn strict_eq(a: &Val, b: &Val) -> bool` | `===`. |
| `lt`, `le`, `gt`, `ge` | `fn lt(a: &Val, b: &Val) -> bool` | `<`, `<=`, `>`, `>=`. |
| `number_to_string` | `fn number_to_string(n: f64) -> String` | `Number.prototype.toString()`. |
| `escape_into` | `fn escape_into(out: &mut String, s: &str)` | Escapes `& < > " '`. |
| `escape` | `fn escape(s: &str) -> String` | Same, returning a new string. |
| `text` | `fn text(out: &mut String, v: &Val)` | Writes an interpolation. |
| `attr` | `fn attr(out: &mut String, name: &str, v: &Val)` | Writes a bound attribute. |
| `html_safe_json` | `fn html_safe_json(v: &serde_json::Value) -> String` | JSON that cannot close a `<script>` element. |

The crate also has a hidden `__private` module that re-exports `serde_json` and `tokio::try_join` for generated code. It is not part of the API.

## Colocated endpoints

A file at `src/routes/api/status/+server.rs` can expose a fixed path directly.

```rust
pub async fn get() -> &'static str {
    "ok"
}
```

The build compiles public async HTTP handlers into the Rust router. Use `get`, `head`, `post`, `put`, `patch`, `delete` or `options`. Extract shared state with `axum::extract::State<std::sync::Arc<crate::AppState>>`. Keep helpers private. A path belongs to one endpoint, page, action or file. Static-only builds reject endpoints.

Handlers use axum directly. Apply the authorization and request validation your API needs. Perk form actions handle session-backed submissions and CSRF checks. For dynamic endpoints, add routes to the router returned by `app.into_router().await?`.
