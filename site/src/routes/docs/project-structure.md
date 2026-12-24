---
title: Project structure
description: The files a Perk app is made of, which names are fixed, and where the generated code and assets end up.
section: Start here
order: 103
---

A Perk app is an ordinary Cargo crate with a build script. The only optional config file is [`perk.toml`](/docs/configuration/) in the crate root. This page describes each piece, using the layout from [Getting started](/docs/getting-started/) and the bundled `examples/account-demo`.

## The layout

```text
my-app/
├── Cargo.toml          perk + perk-compiler (build) dependencies
├── perk.toml        optional settings: [build], [server], [sessions]
├── build.rs            calls perk_compiler::build_script()
├── public/             files served and built as they are: favicon, robots.txt
├── src/
│   ├── app.css         optional: one unscoped stylesheet for every page
│   ├── main.rs         server entry point (or lib.rs + main.rs)
│   ├── sources.rs      crate::sources: data source resolvers and views
│   ├── actions.rs      form action handlers (any module name)
│   ├── lib/            shared components, imported as $lib/….perk
│   │   └── Header.perk
│   └── routes/         one .perk file per web page
│       ├── 404.perk          optional: the not-found page
│       ├── index.perk        → /
│       ├── login.perk        → /login
│       ├── login.native.perk optional: the phone sign-in screen, same URL
│       └── account/
│           └── index.perk    → /account
└── tests/
    └── acceptance.rs   tests against the real router
```

Only three names are fixed: the `src/routes` directory, `crate::AppState`, and `crate::sources`. Everything else is your choice.

## `Cargo.toml`

Two dependencies matter:

```toml
[dependencies]
perk = "0.17"

[build-dependencies]
perk-compiler = "0.17"
```

`perk-compiler` runs at build time. It does not link the server runtime. It does depend on `perk-markdown`, which turns a `.md` route into HTML. `perk` is linked into your binary. The generated code reaches `serde_json` and `tokio::try_join!` through `perk`, so you do not need `serde_json` yourself unless your own code uses it. You will want `serde` (for views), `tokio`, and `axum` (to serve the router).

## `build.rs`

```rust title=build.rs
fn main() {
    perk_compiler::build_script();
}
```

`build_script()` is a convenience wrapper. It reads `src/routes` relative to `CARGO_MANIFEST_DIR`, writes into `OUT_DIR`, and assumes `crate::AppState` and `crate::sources`. On a compile error it prints every page's diagnostics and exits, which fails the Cargo build.

If you need different paths or names, `perk_compiler::compile(&Config { … })` takes them explicitly. See [Compiler API](/docs/compiler-api/).

## `perk.toml`

Optional. The app's settings, in three sections: `[build]` (CSS scoping, Tailwind, the output directory), `[server]` (address, `Secure` cookies, login path, upload limit) and `[sessions]` (memory or a file). `build_script()` reads `[build]` from the crate root and tells Cargo to rebuild when it changes; the app reads the rest at start-up through `perk::config!()`, and the `perk` command reads the address and output directory. Unknown keys fail the build. [Configuration](/docs/configuration/) lists every key.

## `src/routes/`

Every `.perk` file under this directory, at any depth, becomes one route. A `.md` file becomes a route too: the front matter and the rendered body, wrapped by `layout.perk`. See [Markdown pages](/docs/pages-and-routes/#markdown-pages). A `name.native.perk` file is the phone screen for that same route, not a second URL; see [Native screens](/docs/native-screens/). Files with any other extension are ignored, so you can keep notes or fixtures next to pages without affecting the build. The mapping from file path to URL is covered in [Pages and routes](/docs/pages-and-routes/).

Each page is a single file with up to four parts, in any order at the top level:

```perk title=anatomy.perk partial
<script context="module">
  export const prerender = true;    // optional: build-time rendering
</script>

<script>
  import { account } from "$sources"; // data sources this page uses
  let open = $state(false);           // browser state
</script>

<title>Page title</title>              <!-- hoisted into <head> -->

<h1>Markup with {expressions}</h1>     <!-- the template -->

<style>
  h1 { color: rebeccapurple; }        /* one stylesheet per page */
</style>
```

A `layout.perk` in a folder wraps the pages there; see [Pages and routes](/docs/pages-and-routes/#layouts). Shared components live in `src/lib` and are imported with `import Header from "$lib/Header.perk"`; see [Components](/docs/pages-and-routes/#components). `$lib` is the directory next to `src/routes`. It is not a route.

## `crate::AppState`

The generated renderers are typed as `fn render(ctx: &RequestContext<crate::AppState>, input: &RouteInput)`. `AppState` is your type, holding whatever your pages and actions need: service clients, connection pools, configuration. `RouteInput` holds the request's route parameters and query string.

```rust
pub struct AppState {
    pub accounts_service: upstream::AccountsService,
}
```

`RequestContext<AppState>` dereferences to `AppState`, so a resolver writes `ctx.accounts_service.get(…)` directly. The `App` holds the state in an `Arc` and shares it with every request.

## `crate::sources`

This module holds one async function per data source. The function name is the source name that pages import:

```rust title=src/sources.rs
use perk::Error;
use serde::Serialize;

type Ctx = perk::RequestContext<crate::AppState>;

#[derive(Serialize)]
pub struct AccountView {
    pub display_name: String,
}

pub async fn account(ctx: &Ctx) -> Result<AccountView, Error> {
    let user = ctx.require_user()?;
    let record = ctx.accounts_service.get(&user.id).await?;
    Ok(AccountView { display_name: record.display_name })
}
```

A page that says `import { account } from "$sources"` and uses it in a `<DataSource>` causes the generated code to call `crate::sources::account`. A resolver may also take an args struct filled from the route, the query string and the page. If the function is missing or has the wrong signature, `rustc` reports it in the generated file.

Templates read JSON-style names like `data.displayName`, and the compiler converts each segment to snake case (`display_name`) to access the Rust field. Data sent to the browser is built under the template's names, so views need no serde attribute. Read more in [Data sources](/docs/data-sources/).

The generated code only refers to `crate::sources` for sources that pages actually use, so an app with no sources compiles without the module. Keeping an empty `pub mod sources {}` is harmless and saves a confusing error the day you add your first `<DataSource>`.

## Where the generated code goes

`include!` brings the compiler's output into your crate. You can put it anywhere; the demo wraps it in a module:

```rust title=src/lib.rs
pub mod generated {
    include!(concat!(env!("OUT_DIR"), "/perk_generated.rs"));
}
```

Inside `OUT_DIR` the compiler writes:

| Path | Contents |
| --- | --- |
| `perk_generated.rs` | One `page_<name>` module per route with `render` and `render_boxed`, plus `data` and `data_boxed` for pages that load sources, and `manifest()`. |
| `perk_assets/<name>.<hash>.js` | The browser module for each interactive page. |
| `perk_assets/runtime.<hash>.js` | The shared browser runtime, if any page is interactive. |
| `perk_assets/<name>.<hash>.css` | The stylesheet for each page with a non-empty `<style>`. |

Assets are embedded into your binary with `include_str!` or `include_bytes!`, so a release build is a single executable with no asset directory to deploy. They are served under `/_perk/assets/` with a year-long immutable cache header; the hash in the name changes whenever the content does. See [Generated code](/docs/generated-code/) for a walk through the generated file.

## Library plus binary

The demo splits its crate into `lib.rs` (state, sources, actions, and an `app()` function that returns a configured `App`) and a thin `main.rs` that parses arguments and serves. That split lets integration tests in `tests/` build the same app and drive the router in-process:

```rust title=src/lib.rs
pub fn app(upstream_latency: Duration, secure_cookies: bool) -> perk::App<AppState> {
    let state = AppState { accounts_service: upstream::AccountsService::demo(upstream_latency) };
    perk::App::new(generated::manifest(), state)
        .secure_cookies(secure_cookies)
        .action("/account/profile", actions::update_profile)
        .action("/login", actions::login)
        .action("/logout", actions::logout)
}
```

`crate::AppState` then refers to the library's root, which is where the generated code expects it. This layout is recommended for anything beyond a toy. See [Testing](/docs/testing/).

## Actions

Form actions are plain async functions registered with `App::action(path, handler)`. They do not have to live in any particular module; the demo uses `src/actions.rs`. Each takes a `RequestContext` and the submitted `Form` and returns a `Redirect` or an `Error`. See [Form actions](/docs/form-actions/).

## Imported assets

A web page, layout or component can import files relative to its own directory or through `$lib/`. Keep the files under `src/`. Reference the default import directly in `src`, `href` or `poster`.

```svelte
<script>
  import guide from "$lib/guide.pdf";
  import cover from "./cover.jpg?widths=320,640,960";
</script>

<a href={guide}>Download the guide</a>
<img src={cover} sizes="(max-width: 640px) 100vw, 640px" alt="Guide cover">
```

Perk embeds each file in the Rust binary and writes it under `_perk/assets/` on static export. Files with the same bytes and extension share a SHA-256 URL across routes. Production serves them with a one-year immutable cache lifetime. Static exports apply the configured base to every candidate. Ordinary imports preserve the original bytes for images, fonts, PDF, MP3, MP4, WebM, WebAssembly and text files.

For a still PNG, JPEG or WebP image up to 32 megapixels, add `?responsive` for widths of 320, 640, 960, 1280 and 1920 pixels. Or specify up to twelve widths of 1–8192 pixels with `?widths=`. Perk caps widths at the original size and removes duplicates. Use an `img` without explicit `width`, `height` or `srcset`. The compiler supplies those attributes and wraps the image in a `picture` with AVIF and WebP sources, PNG fallback candidates and the original `src`. The browser chooses the image using HTML alone. Image conversion adds build time and increases binary size.

## `public/`

Every file under `public/` is served at the same path and written by `App::build` as it is: `public/favicon.svg` is `/favicon.svg`, `public/img/logo.png` is `/img/logo.png`. Dotfiles such as `.nojekyll` are included; `.DS_Store`, `Thumbs.db` and editor backups are skipped.

The files are built into the binary, like compiled assets, so a server deploy is still one file. They are not content-hashed, so they are served with `Cache-Control: public, max-age=3600` and an `ETag`. The build warns when `public/` holds more than 10 MB; serve large media from a CDN. A public file at the same path as a page, a file under `public/_perk/`, or `public/404.html` alongside a `404.perk` is a compile error.

Files generated from data, such as a sitemap, are [file routes](/docs/prerendering/#files-that-are-not-pages) instead.
