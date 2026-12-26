<p align="center"><img src="site/public/logo.svg" alt="Perk" width="360"></p>

# Perk

**Perk is a Rust web framework for server-side rendering (SSR) with Svelte-style components.**

Write a template, script and stylesheet in a single `.perk` file. Perk compiles
the template into a native Rust render function and generates JavaScript for
the interactive parts. Readers get HTML they can use before JavaScript runs.

[**Open the playground**](https://perk-rs.com/playground/) · [Examples gallery](https://perk-rs.com/examples/) · [Compare frameworks](https://perk-rs.com/docs/comparison/) · [Good first issues](https://perk-rs.com/docs/contributing/#good-first-issues)

[Build your first page](https://perk-rs.com/tutorials/your-first-page/) · [Documentation](https://perk-rs.com/docs/) · [Examples](examples) · [Benchmarks](https://perk-rs.com/benchmark/) · [CLI on crates.io](https://crates.io/crates/perk-cli)

**[New in 0.20](site/src/routes/docs/perk-0-20.md)** · Edit a keyed row on the web, iOS or Android. The [benchmarks](site/src/routes/docs/performance.md#measuring-keyed-row-updates) check that 100 edits render 100 rows, even in a list of 10,000.

[Deploy the Hello example to Render](https://render.com/deploy?repo=https://github.com/nicholas-johnson/perk) as a static site. Review the settings in Render before confirming.

## Start a new app

```bash
cargo install perk-cli
perk new my-app
cd my-app
# If you enabled Tailwind, run npm install first.
perk dev
```

In a terminal, `perk new` asks where to create the project, which starter to
use (app, blog or dashboard), whether to build a static site when the starter
supports it, and whether to enable Tailwind CSS. Press Enter to accept each
default, or run `perk new my-app --yes` to skip the questions.

The default app includes a prerendered home page, a counter, a page that loads
data from a Rust resolver, a layout, a component and tests. `--static` creates
a static site with a `public/` directory and a GitHub Pages workflow.
`--tailwind` enables Tailwind. Inside a Cargo workspace, Perk adds the app to
`members`. Inside this repository it also uses the local crates by path.

| Command | What it does |
|---|---|
| `perk add page blog/[slug]` | Adds a page; also `add layout <dir>` and `add component <Name>` |
| `perk dev` | Runs the app; rebuilds, restarts and updates open pages on save |
| `perk test --coverage` | Runs browser scenarios and reports coverage |
| `perk lsp --stdio` | Starts the language server |
| `perk check` | Checks nullable reads and prop types. Add `--typescript` for stricter checks or `--json` for structured diagnostics |
| `perk types` | Prints TypeScript declarations for routes, projected data and action results |
| `perk routes` | Lists routes, static or per-request, with JS and CSS bytes |
| `perk build [dir]` | Release build, then the app's own `build` (prerender into `dist/`) |
| `perk serve [addr]` | Release build, then the app's own `serve` |
| `perk native run macos` | Opens a local SwiftUI debug app on macOS 14 or newer |
| `perk native inspect /editors --json` | Shows source instances, writable state, timers and projected fields |
| `perk native replay /editors tests/editors.json` | Runs an offline [interaction fixture](examples/native-controls/tests/editors.json) |
| `perk native build macos` | Builds and verifies an ad hoc signed release `.app` for local use |
| `perk native run ios` | Builds the `.native.perk` screens into an iOS or Android app and opens it; `native build` makes the file a store takes |

From a checkout, `cargo run -p perk-cli -- <command>` runs it without
installing. See [CLI](https://perk-rs.com/docs/cli/) for every option.

## Repository guide

```
crates/perk-compiler   .perk parser, expression checker, Rust + JS codegen, browser runtime
crates/perk            request context, sessions, CSRF, router, JS value semantics
crates/perk-cli        the `perk` command: new, add, dev, check, lsp, types, routes, build, serve, native
crates/perk-test       Rust API and embedded runner for test, browser and coverage
crates/perk-native-spec   what a phone screen means: the reference the iOS and Android runtimes are tested against
examples/account-demo     the proposal's static article and account page, with phone screens that sign in
examples/lending-library  two readers competing for one copy on web and mobile
examples/checklist        an online web editor and native offline conflict review
examples/hello            a greeting and a counter, as a page and a phone screen
examples/todos            a to-do list stored per browser, with no page JavaScript, and as a phone screen
examples/navigation       route matching, layout resets, navigation and shared component state
examples/streaming        compare buffered, client-loaded and streamed activity lists
examples/test-pages       small single-feature pages, with server and Rust-vs-browser parity tests
site                      generator for perk-rs.com (docs, tutorials, landing page)
editors/vscode            Perk language client and syntax highlighting for VS Code and Cursor
```

## Perk Test

Run `cargo run -p perk-cli -- test -p hello install` to install Chromium, then
`cargo run -p perk-cli -- test -p hello --coverage` to exercise the running
Hello app. The [Perk Test guide](crates/perk-test/README.md) covers
TypeScript and YAML, the interactive harness, MCP and shared mobile scenarios.

## Test pages

`examples/test-pages` has a small page for each feature: escaping,
number formatting, attributes, truthiness, comparisons (including UTF-16 string
order), loops, state, nested blocks, the handoff payload, client loading and
forms, plus a blog with nested layouts and a `[slug]` segment, source
arguments from the route, the query string and the page, a client source that
loads again when its `$state` argument changes, a prerendered page with a
static `__data.json`, and shared components imported from `src/lib`. Browse them with:

```bash
cargo run -p test-pages
```

`tests/pages.rs` checks what the server sends. `tests/parity.rs` checks the
framework's central promise: it loads each page's real browser module and the
real runtime in Node, renders every block, and requires the same HTML Rust
produced, including after state changes and for client-loaded data. It needs
`node` on `PATH`; it is skipped locally without it and required in CI.

The parity tests found one real divergence, now fixed: `NaN` and `Infinity`
used to render in Rust but reach the browser as `null`, because the handoff
payload is JSON. Rust now renders non-finite floats as `null` too, and the
`/nan` page keeps it covered.

## The website

`site/` serves perk-rs.com. Docs and tutorials are Markdown files under
`site/src/routes`, wrapped by the layout in that folder. Every `perk` code
block is compiled by the real compiler during the build; the generated Rust
and JavaScript appear under the sample, and a sample that stops compiling
fails the build. Internal links and anchors are checked too.

```bash
rustup target add wasm32-unknown-unknown
sh site/build-playground.sh
cargo run -p site -- build
```

```bash
python3 -m http.server 4180 --directory site/dist
```

`.github/workflows/pages.yml` runs the tests on pull requests. On pushes to
`main`, `.github/workflows/release.yml` runs that same workflow, including
the GitHub Pages deployment. Alongside the framework, compatibility and Redis
checks, CI runs the [full example suite](examples/tests#continuous-integration)
in Chromium, on Android and on iOS. Deployment, tagging and publication wait
for all three example reports, including both repeats of each cross-device test.

For a specific release version, update `workspace.package.version`, run
`python3 .github/scripts/sync-versions.py` and `cargo update --workspace`,
then push the reviewed commit to `main` **without a tag**. The release
workflow tests that commit before tagging it. For an automatic patch, CI
prepares the version change once and applies the same patch to every test
job and the release job.

## Run it

```bash
cargo test
```

The live session tests need a disposable Redis server. Run them explicitly
with the address of your test instance.

```bash
PERK_TEST_REDIS_URL=redis://127.0.0.1:6379 cargo test --locked -p perk --all-features --lib session::tests::redis -- --ignored
```

```bash
cargo run -p hello
```

```bash
cargo run -p todos
```

```bash
cargo run -p account-demo -- serve 127.0.0.1:3000
```

- [Hello](examples/hello) runs on <http://127.0.0.1:3010>. Try the greeting and counter to see `bind:value` and `$derived` on the web and in the native screen.
- [Todos](examples/todos) runs on <http://127.0.0.1:3011>. Rust renders the task styles with `class:` directives. Forms and filter links work without JavaScript. Each browser has its own list until the server stops.
- [Account demo](examples/account-demo) runs on <http://127.0.0.1:3000>. Sign in, edit your name, then cancel to restore the saved value. Show recent activity and refresh it independently of the profile.
- [Lending Library](examples/lending-library) runs on <http://127.0.0.1:3033>. Choose a different reader on each screen and try borrowing the last copy.
- [Offline Checklist](examples/checklist) runs on <http://127.0.0.1:3032>. Join the same team, make conflicting edits and reconnect the phone.

[Run the five example apps and their tests](examples/tests) in Chromium, on iOS and on Android. The [implementation log](examples/FRICTION.md) records difficulties and framework fixes.

```bash
cargo run -p account-demo -- build dist
```

For development, run it under `perk dev` instead:

```bash
cargo run -p perk-cli -- dev -p account-demo --addr 127.0.0.1:3000
```

Then save a `.perk` page or any Rust file in the workspace. `perk dev`
rebuilds the app and restarts it, and open pages update in place:

- **Stylesheet-only changes** swap the `<link>`. Nothing else on the page is
  touched, so focus, typed text and open panels stay as they were.
- **Other changes** fetch the page again and update the body node by node, so
  unchanged elements keep focus and typed text. The running page module is
  stopped and the new one starts with the old `$state` and the data the page
  had loaded in the browser. That data shows until a fresh copy arrives,
  because the resolver may have changed. A block that re-renders because of
  restored state is rebuilt, so text typed inside it is lost.
- **When an update can't be done in place** (the page now redirects or
  errors, say), the page reloads and restores its scroll position and
  `$state`.

- **No dropped requests.** The dev process owns the listening socket and hands
  it to each new copy of the app, so requests made during a restart wait
  instead of failing. Apps adopt the socket with `perk::dev::listener(addr)`.
- **You stay signed in.** Sessions are saved under `target/perk-dev/`, so a
  restart doesn't sign you out.
- **Errors show in the browser.** If a build fails, the last good build keeps
  running and open pages show the compiler's diagnostic over the content. If
  nothing is running yet, the dev process serves a page with the error
  itself. Either way, the page updates once the build succeeds.
- Saving a file that doesn't change the binary doesn't restart anything.

Dev mode adds `/_perk/dev.js` and `/_perk/dev/events`, and it serves prerendered
pages with `no-cache`. It is on only when `perk dev` starts the app
(`PERK_DEV=1`); `serve` and `build` are unchanged.
`perk dev` also builds with `PERK_DEV=1`, which adds the hooks the dev
client needs to the page runtime. A plain `cargo build` leaves them out, and a
page whose runtime lacks them falls back to a full reload.

`serve` imitates a 25 ms round trip to the accounts service. Sign in at
`/login` as Alice or Bob (demo accounts with no password). Its `perk.toml`
sets `[sessions] store = "file"`, so sessions are written
to `sessions.json` in the working directory, and stopping the process and
starting it again keeps the sign-in. `build` writes the prerendered routes and
assets to `dist/` and prints JavaScript and CSS bytes per route. It does not
touch the session file.

## How a page compiles

The [account page](examples/account-demo/src/routes/account.perk) initializes an editable draft with `$state(account.displayName)` and binds it to the name field. The compiler emits the following pieces.

- **Rust**: `render(ctx, param)` loads every `load="server"` source at once with
  `try_join!` (each source once per request), escapes every bound value, and
  writes the HTML.
- **Blocks**: anything that reads `$state` or loads on the client becomes a
  block. Rust renders its initial state between `<!--perk:bN-->` markers. The
  browser module gets a render function for it, plus its dependencies.
- **Handoff payload**: if a browser-rendered block reads server data, the
  compiler serializes only the fields it reads. Here that is
  `{"s":{"account":{"displayName":"…"}}}`; the view's `email` never leaves the
  server. The JSON is escaped so it can sit safely inside an HTML `<script>`.
  Hydration reads it, so attaching the page makes no request.
- **Page data**: the page answers `GET /account/__data.json` (see
  [Page data](#page-data-__datajson) below). The browser fetches
  `/account/__data.json?__only=activity` when the activity region first
  appears and again when you choose Refresh activity or Retry.
- **Assets**: the account page loads its own module, the core runtime and
  the client loader. Run `perk routes` to see the bytes for each part and a
  gzip estimate. The article and login form ship no JavaScript.

## Page data (`__data.json`)

The resolvers in `src/sources.rs` are the app's backend-for-frontend. Each
route that loads a source gets one endpoint, next to the page, in the style
of SvelteKit's `__data.json`. There is no per-source API.

```
GET /blog/notes/comments/__data.json?page=2               the sources the HTML loads
GET /account/__data.json?__only=activity                  named sources (client loads, Retry)
```

- **Request**: the path carries the route's `[params]`. The query string is
  the page's own query plus, for client loads, `__only=a,b` and any `$state`
  arguments. Keys starting with `__` are reserved and never reach a resolver.
  The session cookie is read as for the page.
- **Response**: `{"s":{"<source>":<data>}}`, the same shape as the inline
  payload. Without `__only` it holds the sources the page loads with
  `load="server"`; with it, the named ones (any source the page loads). The
  page's sources resolve concurrently.
- **Fields**: only those the page's templates read, including its layouts and
  components, through `{#each}` items and `.length`. An unread view field is
  never serialized, here or in the payload.
- **Errors** are JSON, `{"error":"…"}` with the error's status: `400` for
  malformed arguments (``invalid arguments for `comments`: …``) or a source
  the page doesn't load, `401` (not a redirect) when a resolver needs a
  signed-in user, `403` for a request the browser marks `Sec-Fetch-Site:
  cross-site`, `5xx` for upstream and internal errors.
- **Headers**: `Cache-Control: private, no-store`, `Vary: Cookie`, and
  `Server-Timing: sources;dur=…, render;dur=…`.
- **Prerendered pages** write a static `__data.json` during `app.build`
  (`dist/snapshot/__data.json`). The router serves it with the page's cache
  headers; `?__only=` still runs live.

### Arguments

A resolver can take one args struct:

```rust
#[derive(Deserialize)]
pub struct CommentsArgs {
    pub slug: String,           // the route's [slug]
    #[serde(default = "first")]
    pub page: u32,              // ?page=2
    pub per: u32,               // args={{ per: 2 }} on the page
}

pub async fn comments(ctx: &Ctx, args: CommentsArgs) -> Result<CommentsView, Error> { … }
```

```perk
<DataSource source={comments} load="server" args={{ per: 2 }} let:data>
```

Arguments come from the query string, then the route's parameters, then the
page's `args={{ name: expr, short }}`, later ones winning, so a visitor's
query cannot override the path or the page. They are decoded the way a query
string is, so `"2"` becomes `2u32`. `args` can read literals and route
parameters, and on a `load="client"` source, `$state`: the browser sends the
current value and loads again when it changes (`examples/test-pages`'s
`/pager`). Reading `$state` on a server load, or another source's data, is a
compile error, as is loading one source twice on a page with different
`args`. A resolver with no arguments is `async fn(ctx: &Ctx)`, as before. A
type that isn't a resolver gets a compile error that says what one looks like.

### Views

Templates read camelCase names (`data.displayName`) and views keep their Rust
names (`display_name`). The renderer reads the Rust field, and the projection
looks up each serde key as the template wrote it, then in snake case, and
sends it under the template's name. `#[serde(rename_all = "camelCase")]` is
no longer needed, and views that keep it still work. A value a template uses
whole (rendered directly, or handed whole to a handler) is sent whole, with
its object keys in camelCase.

### Tailwind CSS

Tailwind is off by default. To turn it on, set it in the crate's
`perk.toml` (`perk new --tailwind` does this):

```toml
[build]
tailwind = true
```

`perk_compiler::Build::new().tailwind().run()` in `build.rs` still works
and does the same.

Then use utility classes in any `.perk` template. The build runs the Tailwind v4
CLI once and writes one minified, content-hashed stylesheet. Every page links
that stylesheet before its own `<style>` block, so page styles still win.
`build` reports the stylesheet in each route's CSS bytes.

- **CLI**: the build uses the first of these that it finds:
  `$PERK_TAILWIND`, the crate's `node_modules/.bin/tailwindcss` (from
  `npm install -D @tailwindcss/cli`), or the
  [standalone `tailwindcss`](https://tailwindcss.com/blog/standalone-cli) on
  `PATH`. If none is found, the build fails and says how to install one.
  An npm-installed CLI outside the crate works for the default input. A
  `src/tailwind.css` that writes `@import "tailwindcss"` needs the CLI
  installed in the crate, or the standalone CLI.
- **Input**: with no `src/tailwind.css`, the build uses
  `@import "tailwindcss" source(none); @source "./src/routes";`, and adds
  `@source "./src/lib";` when that directory exists. Add `src/tailwind.css`
  to use `@theme`, plugins, or more `@source` paths, or point
  `[build] tailwind_input` at another file.
- Class names must appear whole in the template, as Tailwind requires. Use
  `"bg-red-500"`, not `"bg-" + color`.

### The language boundary

Template expressions support field reads, `.length`, literals,
arithmetic, ternaries, optional field access, nullish fallback,
`!`, `&&`, `||`, `===`, `!==`, `<`, `<=`, `>`, and `>=`. In Rust they are
evaluated through `perk::js::Val`, which follows JavaScript's rules for
truthiness, strict equality, comparing UTF-16 strings, `.length`, and number
formatting. [Portable helpers](https://perk-rs.com/docs/expressions/#portable-helpers)
include `Math.round(price)`, `Math.max(a, b)` and `.includes()` on a local state
array. The compiler rejects arbitrary function calls at build time.

```
error: `formatDate(…)` cannot be rendered by the Rust server renderer
 --> src/routes/account.perk:3:15
  |
3 |   <h1>Joined {formatDate(data.joined)}</h1>
  |               ^
  = help: Rust has to produce exactly the same text as the browser. Compute this value in the source's resolver and expose it as a field on the view …
```

Event handlers (`onclick={…}`) can be any JavaScript, because they run only in
the browser. Assigning to a `$state` variable updates the blocks that read it.

## Progressive forms

The [profile editor](examples/account-demo/src/routes/account/profile.perk)
posts to one [Rust action](examples/account-demo/src/actions.rs) from plain
HTML, an enhanced browser form and the native account screen.
`use:enhance="profile"` refreshes the source with `depends="profile"` after
a successful save. Field errors keep the draft. A lost response offers a GET
to check the result. See the [P3 test matrix](roadmap/p3-forms-and-data.md).

## Acceptance tests

`examples/account-demo/tests/acceptance.rs` runs against the real router:

1. The article prerenders to `article/index.html` with no `<script>`, and
   `js_bytes == 0`.
2. A signed-in `GET /account` contains `<h1>Hello, Alice Liddell</h1>` in raw
   HTML and makes exactly one upstream read. The payload holds only
   `displayName`, never the upstream email. Starting the browser module makes no additional account read.
3. Alice and Bob each get only their own data, through both the HTML path and
   `__data.json`. `?__only=activity` runs only that resolver. An anonymous
   request gets a JSON 401 and a cross-site request gets 403. Neither the
   payload nor `__data.json` contains the view's unread `email` field.
4. A profile form post with a CSRF token redirects to `/account`, and the next
   render shows the new name. Posts with a missing token, a foreign `Origin`, or
   an empty name are rejected.

The browser half was checked by hand in Chromium:

- Loading `/account` and attaching the handlers made no `__data.json` request.
- The editor opened with the payload's name.
- The first "Show recent activity" click made exactly one
  `/account/__data.json?__only=activity` request.
- With the server stopped, the click showed Retry; after a restart, Retry made
  one more `__data.json` request and rendered the list.
- On test-pages' `/pager?step=10`, each new `page` made one
  `/pager/__data.json?step=10&page=N&__only=numbers` request, and going back
  to a page already seen made none.
- Saving through the real form updated the greeting.

## Security defaults

- Sessions use an opaque 256-bit cookie (`HttpOnly`, `SameSite=Lax`, and `Secure`
  unless the app turns it off; the demo does so on loopback) with server-side
  state.
- The session id rotates at sign-in, and the CSRF token with it.
- Sessions expire after 12 hours without use, in every store.
- Every action checks the CSRF token with a constant-time comparison and
  checks `Origin`.
- Every `<form method="post">` gets its CSRF token automatically, whether Rust
  or the browser renders the form.
- Personalised responses are `private, no-store` with `Vary: Cookie`, and
  `__data.json` always is.
- `__data.json` refuses cross-site requests, answers errors as JSON (a 401,
  never a redirect), and sends only the fields the page's templates read.
- Every request-time page carries a `Server-Timing` header with `sources;dur=…` and
  `render;dur=…`, which separates upstream latency from render CPU time.

### Persistent sessions

The cookie stays an opaque id. The user id and the CSRF token stay on the
server. `App::new` keeps that map in memory, so a restart of a process that
never opted in still signs everyone out. To keep the map, name a file in
`perk.toml`:

```toml
[sessions]
store = "file"
path = "sessions.json"
```

or pass one in code, which wins over the file:

```rust
let app = account_demo::app(Duration::from_millis(25), secure)
    .session_store(perk::SessionStore::persistent("sessions.json"));
```

The file is rewritten when a session is created, used, or destroyed. A new
process that opens the same path accepts the old cookie: the visitor is still
signed in, and a CSRF token from a page loaded before the restart still
matches. The idle clock is stored in the file, so a restart does not extend
it. On Unix the file mode is `0600`.

The account demo's `serve` command uses `sessions.json` in the working
directory. `perk dev` keeps using `target/perk-dev/<package>/sessions.json`
and ignores `session_store` and `[sessions]`, so a rebuild does not sign you
out either.

Two processes must not share the file. There is no lock. To run several
instances, use a shared store.

### Shared sessions

Build `perk` with the `redis` feature and every instance pointed at the same
Redis server shares one set of sessions. A visitor who signs in on one
instance is signed in on all of them, and signing out anywhere signs out
everywhere. The default build has no Redis dependency.

```toml
perk = { version = "0.20", features = ["redis"] }
```

```rust
let app = account_demo::app(Duration::from_millis(25), secure)
    .session_store(perk::SessionStore::redis("redis://sessions.internal:6379")?);
```

Each session is one key, `perk_session:<id>`, holding the user id and the CSRF
token as JSON. Every read or write resets the key's expiry, so Redis drops
abandoned sessions by itself. Sign-in deletes the old key and writes the new
one in one `MULTI`. Anything that speaks the Redis protocol at version 6.2 or
later works, Valkey included. To keep two applications on one database apart,
change the prefix:

```rust
let sessions = perk::RedisSessions::new(&url)?.with_prefix("shop_session:");
let app = app.session_store(perk::SessionStore::custom(sessions));
```

Nothing connects until the first request needs a session. Each Redis call
times out after two seconds. If Redis is down, visitors appear signed out
and posts fail their CSRF check; the store never falls back to trusting the
cookie. Only `redis://` URLs work today; `rediss://` (TLS) needs one of the
redis crate's TLS features, which Perk does not turn on.

Redis fits because it is what most deployments already run for this. Expiry
is built in, so no sweeper process is needed. A session costs one round trip
per request, and `GETEX` reads the session and resets its clock in one call.

### Your own session backend

Implement `perk::SessionBackend` to keep sessions anywhere else, such as a
Postgres table, then pass it to `SessionStore::custom`:

```rust
use std::time::Duration;
use perk::{BackendError, BoxFut, SessionBackend, SessionData};

struct PgSessions { /* a pool, created lazily */ }

impl SessionBackend for PgSessions {
    // Return the row unless it has been idle longer than `idle`; bump last_seen.
    fn get<'a>(&'a self, id: &'a str, idle: Duration)
        -> BoxFut<'a, Result<Option<SessionData>, BackendError>> { todo!() }
    // Insert or replace the row and set last_seen to now.
    fn put<'a>(&'a self, id: &'a str, data: &'a SessionData, idle: Duration)
        -> BoxFut<'a, Result<(), BackendError>> { todo!() }
    fn delete<'a>(&'a self, id: &'a str)
        -> BoxFut<'a, Result<(), BackendError>> { todo!() }
    // Optional: `rotate` (delete the old id, put the new one) defaults to
    // delete-then-put; override it to do both in one transaction.
}

let app = app.session_store(perk::SessionStore::custom(PgSessions::new(url)));
```

The store keeps the policy, so every backend gets it. It generates the
256-bit ids and CSRF tokens. It refuses malformed ids before they reach the
backend. It rotates the id at sign-in, compares CSRF tokens in constant time,
and treats a backend error as "no session". A backend only stores what it is
given and enforces the idle timeout it is passed.

The request context reads sessions synchronously. A custom backend's futures
run on a thread with its own Tokio runtime, and the request waits for the
answer. On a multi-threaded runtime, the default for `#[tokio::main]`, it
waits through `block_in_place`, so other requests keep running. Create
connections on first use, inside the backend's futures, not on the
application's runtime.

Sessions expire after 12 hours without use, whatever the backend. To change
that, use `SessionStore::new(idle)` for memory or `.with_idle_timeout(idle)`
on any store.

### Layouts and route parameters

`layout.perk` in a folder wraps the pages in that folder and is not itself a
URL. Nested folders nest layouts, outermost first. The layout marks where the
page goes with `<slot />`. Its `<style>` is concatenated ahead of the page's
and scoped to the layout. The document title is the page's, or the nearest
layout's when the page has none.

`blog/[slug].perk` is `/blog/{slug}`. A route may contain several `[param]`
segments, a rest segment (`[...path]`, which has to be last) and optional
segments (`[[slug]]`). Each parameter is part of the page: the generated
module has a `Params` struct, `{slug}` is in scope, and every source the page
loads gets those parameters as arguments (a resolver reads them with an args
struct, as in [Arguments](#arguments)). A dynamic page is prerendered for the
values `App::entries` lists, and for any a prerendered page links to.

### Routing and opt-in navigation

The [reading room](examples/navigation) demonstrates groups, layout resets,
parameter matchers, nested error pages and canonical slashes.
Run `cargo run -p navigation-demo` and open http://127.0.0.1:3020.
Only pages that opt in with `export const navigate = true` ship navigation JS.
See [P4](roadmap/p4-routing-and-navigation.md) for browser and native checks.

### HTML streaming and typed operations

Run `cargo run -p streaming-demo` and open http://127.0.0.1:3030/streaming.
Compare `/buffered` and `/client` with the same 500 ms activity resolver.
Visit [`/parallel`](examples/streaming/src/routes/parallel.perk) to see a quick
summary arrive before the slow list. Use `load="stream"` when sections must
appear in document order even with JavaScript disabled.
The [P5 measurements](roadmap/p5-advanced-features.md) also cover portable
expression helpers, shared component state and the account demo's
[typed queries and commands](examples/account-demo/src/operations.toml).
Use matching 0.20 versions of the CLI, compiler and runtime. See the [compatibility and upgrade guide](site/src/routes/docs/compatibility.md) before deploying a new version.

### Components

A page or a layout imports a shared `.perk` file and renders it by name:

```perk
<script>
  import Header from "$lib/Header.perk";
  import Card from "$lib/Card.perk";
</script>

<Header label="Notes" />
<Card title="Today">
  <p>Three things.</p>
</Card>
```

`$lib` is `src/lib`, the directory next to `src/routes`. A relative path ending
in `.perk` works from the importing file, which is how one component imports
another. The import is one line. The name starts with an uppercase letter, and
that name is the tag.

The compiler inlines the component, the same way it inlines a layout. Rust and
the browser walk one tree. The first use keeps the component's `$state` names;
further uses on the page get their own. Its `<style>` is concatenated ahead of
the importer's, nested components first, and scoped to that file. Layout
composition still puts the outer layout first and the page last, so the page's
rules win when they match the same element. Slot children stay in the parent's
scope.

A prop is a name the component template reads. It is a static string or one
`{expr}`. A path prop can be read by field (`user={data.author}`, then
`{user.name}`). A `let name = "…"`
in the component is a default, and an event on the tag lands on the root
element. `<slot />` receives children with no `slot` attribute, and
`<slot name="title" />` receives those marked `slot="title"`. Children stay in the parent's
scope. A component can contribute [head tags](site/src/lib/Seo.perk). Set
`prerender` on the page or layout. A source imported by a component follows the pages that use it.

### CSS scoping

Scoping is on for every page, layout, and component `<style>`. The compiler
adds `data-perk="…"` to the elements that file owns and rewrites each selector
onto the last compound (`h1` becomes `h1[data-perk="…"]`, and `a::before` becomes
`a[data-perk="…"]::before`). The value is a hash of that file's style text, so
identical CSS shares a marker and different CSS does not. A declaration
block is copied as written. A file with no
`<style>` is left unmarked, and a parent's selectors do not reach into it.

`html`, `body`, and `:root` stay as written. The document shell is not in the
template, so a scope attribute there would never match.

`:global(selector)` and a `:global { … }` block emit those rules unscoped.
`<style global>` leaves the whole block unscoped and does not mark the file.
The runtime inserts `.perk-loading` and `.perk-error` itself, so style them with
`:global`.

Turn scoping off for an app in `perk.toml` (see
[Configuration](#configuration)):

```toml
[build]
css_scope = false
```

A missing file, or a file that does not set the key, leaves scoping on. A
top-level `css_scope = false`, from before the file had sections, still works.

### Configuration

`perk.toml`, next to `Cargo.toml`, is an app's one configuration file. The
compiler reads `[build]` from `build.rs`, the `perk` command reads it to find
the address and output directory, and the app reads `[server]` and `[sessions]`
when it starts. Every key is optional; a missing file means the defaults below.

```toml
[build]
css_scope = true                     # scope <style> blocks to their file
tailwind = false                     # one app-wide Tailwind stylesheet
tailwind_input = "src/tailwind.css"  # default: this file if it exists, else all of Tailwind
dist = "dist"                        # where `perk build` writes

[server]
addr = "127.0.0.1:3000"              # where `serve` and `perk dev` listen
secure_cookies = true                # default: unset, and the app decides
login_path = "/login"                # where pages that need a user redirect
# upload_limit = 33554432            # form body, in bytes; default 8 MiB

[sessions]
store = "memory"                     # "file" keeps sessions across restarts; "redis" shares them
path = "sessions.json"               # the file for store = "file"
# url = "redis://127.0.0.1/"         # the server for store = "redis" (needs the `redis` feature)
# idle_minutes = 720                 # sign out after this long idle
```

An unknown key or section is an error that names the file, line and key:

```text
error: perk.toml:3:1: unknown key `port` in [server], expected one of `addr`, `secure_cookies`, `login_path`, `upload_limit`
```

A section's key written at the top level is told where it belongs.

The app picks the settings up with `perk::config!()`, which returns the
`perk.toml` the app was built with (the build script copies it into
`OUT_DIR`, so a deployed binary needs no file beside it), and
`App::configure`:

```rust
let config = perk::config!()?;
let app = perk::App::new(generated::manifest(), state).configure(&config);
let listener = perk::dev::listener(&config.server.addr).await?;
```

Builder calls such as `.secure_cookies(..)`, `.login_path(..)`,
`.upload_limit(..)` and `.session_store(..)` win over the file, before or
after `configure`. Apps
made by `perk new` already do all of this.

At start-up, environment variables named `PERK_<SECTION>_<KEY>` override
`[server]` and `[sessions]`, so a deploy need not edit the file:
`PERK_SERVER_ADDR=0.0.0.0:8080`, `PERK_SERVER_SECURE_COOKIES=true`,
`PERK_SERVER_LOGIN_PATH=/sign-in`, `PERK_SESSIONS_STORE=file`,
`PERK_SESSIONS_PATH=/var/lib/app/sessions.json`. Booleans take
`true`/`false`/`1`/`0`. `PERK_CONFIG=/etc/app/perk.toml` reads a whole
file instead of the built-in one. `[build]` keys have no overrides; change the
file and rebuild.

The schema lives in the `perk-config` crate, which the compiler, runtime
and CLI share; `perk::Config` and `perk_compiler::FileConfig` are its
`Config`.

## Current capabilities and limits

- The accounts service defaults to in-memory records. The [production checks](roadmap/p17-1-production-readiness.md)
  exercise the HTTP client against a local fixture through Apache.
- **Scripts** use Oxc for JavaScript scope resolution and TypeScript erasure.
  `$derived` accepts pure template expressions. See the [quantity editor](examples/test-pages/src/routes/quantity.perk)
  for numeric and checkbox bindings, and the [receipt](examples/test-pages/src/routes/receipt.perk)
  for a server-only calculation with no JavaScript.
- **State** can start from a literal or, on the web, a projected server field.
  The [editor](examples/test-pages/src/routes/editor.perk) binds keyed rows,
  preserves edits across refreshes and cleans up subscriptions on removal.
- **Updates** change eligible text and attributes directly. Structural changes
  use reconciliation. Use `{#key}` to reset a subtree.
- **Components** support [typed props, aliases, rest forwarding and local snippets](roadmap/components.md).
  Lifecycle hooks and `bind:this` run in the browser.
- **Server-rendered loops** let each reactive block read its row and index.
  The [selection example](examples/test-pages/src/routes/reactivity.perk)
  uses `selected === i` to display the chosen row’s name.
- **Sources** accept scalar arguments and [nested filters and lists](examples/architecture/src/routes/index.perk).
  Decode structured fields with [`perk::structured`](examples/architecture/src/lib.rs).
  Keep query strings small and omit secrets. A page loads each source with one set
  of `args`. A handler can call `reload("source")`, and `App::command` accepts
  a JSON body. Run `perk types` for [projected declarations](roadmap/typescript.md).
  A failed client load shows a Retry button.
- **Components**: a prop that is not a path has no fields. The first use keeps its `$state`
  names; further uses on the page get their own. See [Components](#components)
  above.
