---
title: Prerendering
description: Render public pages once instead of on every request, write them to static files, and know what prerendered pages cannot do.
section: Server
order: 404
---

A page whose content is the same for every visitor does not need to be rendered on every request. Mark it for prerendering and Perk renders it once, with no request and no session, then serves that HTML for every request. The same HTML can also be written to disk and served from any static host.

## Marking a page

Add a module script with `export const prerender = true`:

```perk title=article.perk
<script context="module">
  export const prerender = true;
</script>

<title>Why render on the server?</title>

<article>
  <h1>Why render on the server?</h1>
  <p>A visitor should be able to read a page before any script runs.</p>
</article>
```

The `<script context="module">` block is separate from the ordinary page `<script>`. The compiler reads one thing from it: `export const prerender = true` or `false`. Any other value is a compile error. The rest of the module script is ignored, and it is not included in the browser module.

### For a whole folder

The same module script in a `layout.perk` prerenders every page under it. A page can opt back out with `export const prerender = false`; the page's own setting wins, then the nearest layout's:

```perk partial title=src/routes/docs/layout.perk
<script context="module">
  export const prerender = true;
</script>

<nav><a href="/docs">Docs</a></nav>
<slot />
```

This article has no state and no handlers, so the compiler emits no JavaScript for it. The test `article_builds_to_static_html_without_javascript` checks that the built `article/index.html` contains no `<script` at all, and that the route reports `js_bytes == 0`.

## Two ways to use prerendered pages

### Served by the app

When you call `App::into_router()`, it first calls `App::prerender()`, which renders every route marked `prerender`. The router then serves the stored HTML for those paths, with no rendering per request:

```http
GET /article HTTP/1.1

HTTP/1.1 200 OK
content-type: text/html; charset=utf-8
cache-control: public, max-age=300
```

Rendering happens once per router, at startup. If you change data a prerendered page depends on, restart the server to see it.

`public, max-age=300` lets browsers and shared caches keep the page for five minutes. That is safe because a prerendered page cannot depend on the session (see below). Prerendered responses have no `Server-Timing` header, because there is nothing to time.

If any prerendered page fails to render, `into_router` returns the error, and the app does not start. That is deliberate: a broken public page should stop a deploy, not show up as a `500` later.

### Written to disk

`App::build(dir)` prerenders the same routes and writes them, together with their `__data.json`, every [prerendered file route](#files-that-are-not-pages), `404.html` from [`404.perk`](/docs/errors/#not-found), the files in [`public/`](/docs/project-structure/#public) and every compiled asset, into a directory:

```rust
let app = account_demo::app(Duration::ZERO, true);
let report = app.build(&PathBuf::from("dist")).await?;
for file in &report.files {
    println!("{file}");
}
```

Route paths map to files like this:

| Route | File |
| --- | --- |
| `/` | `index.html` |
| `/article` | `article/index.html` |
| `/docs/intro` | `docs/intro/index.html` |

Assets go under `_perk/assets/`, for example `_perk/assets/article.3f2a9c10.css`. The paths in the HTML are root-relative (`/_perk/assets/…`) unless `[build] base` says otherwise. Serve the directory from the root of a domain, or set `base` when the host mounts it in a subdirectory. See [Deployment](/docs/deployment/#optional-export-static-files).

`App::build` writes all assets, including those of routes that are not prerendered. It does not write anything for request-time routes; they still need the server. It fails if a page fails to render or a [link is broken](#links-are-checked); `BuildReport::files` lists what it wrote.

The reference app wires this to a subcommand:

```bash
cargo run -p account-demo -- build dist
```

This is the demo's own `main.rs`, not a Perk command. Your app decides how to expose `build`. See [CLI](/docs/cli/).

## What a prerendered page cannot do

A prerendered page is rendered with a context that has no request, no cookie and an empty, throwaway session store.

### Reading the session fails loudly

If a resolver used by a prerendered page calls `ctx.require_user()`, it gets an error instead of `Unauthorized`:

```text
internal error: a prerendered route read the session; remove `prerender` or load this source on the client
```

So `into_router` and `build` fail instead of producing a page that was rendered for nobody. The fixes are in the message:

- **Remove `prerender`** if the whole page is personal. It becomes a normal request-time page.
- **Load the personal part on the client.** Keep the page prerendered and wrap the personal data in `<DataSource load="client">`. The static HTML contains a loading placeholder, and the browser fetches the data with the visitor's cookie from the page's `__data.json?__only={name}`, which runs live even though the page is static. See [Client loading](/docs/client-loading/).

```perk title=home.perk
<script context="module">
  export const prerender = true;
</script>
<script>
  import { account } from "$sources";
</script>

<title>Home</title>

<h1>Welcome</h1>
<DataSource source={account} load="client" let:data>
  <p>Signed in as {data.displayName}.</p>
</DataSource>
```

> [!NOTE]
> On a page like this, an anonymous visitor's request for `account` gets `401`, and the region shows the error message and a Retry button. Use a static `<template slot="failure">` with a sign-in link for a friendlier [failure message](/docs/client-loading/). It applies to all failures, including network errors.

### `ctx.user()` does not fail

Only `require_user` has the build-time check. `ctx.user()` simply returns `None` during prerendering, so a resolver that uses it renders the anonymous version of the page, and every visitor gets that version, signed in or not. Avoid `ctx.user()` in sources used by prerendered pages.

### POST forms are rejected

A `<form method="post">` on a prerendered page is a compile error. The token would belong to a session created in the throwaway build-time store, which no visitor will ever have. Keep forms on request-time pages. `404.perk` is always prerendered, so a post form there is the same error.

## Dynamic routes

A dynamic route is prerendered for the parameter values you list, plus any that other prerendered pages link to. List them with `App::entries`, typed by the route's generated `Params`:

```rust
use std::sync::Arc;
use crate::generated::page_blog__slug_::Params;

perk::App::new(generated::manifest(), state)
    .entries(|state: Arc<AppState>| async move {
        Ok(state.posts.iter().map(|p| Params { slug: p.slug.clone() }).collect())
    })
```

Each page's module is named after its file, with every character other than a letter or digit replaced by `_`: `src/routes/blog/[slug].perk` is `page_blog__slug_`. `Params` has one `String` field per `[param]`, and the compiler implements `perk::RouteParams` for it, so a typo in a field is a compile error and the entries always reach the right route.

Rendering then crawls: it starts from every fixed prerendered page and every listed entry, renders each, and follows links to prerendered pages it has not rendered yet. A root path (`href="/…"`) is used as written. A relative path is joined to the page that contains it. A `[build] base` prefix is stripped first, so `href="/docs/guide"` with `base = "/docs"` is the page `/guide`. A page that every post links to, such as a tag page, is found without being listed. Listing every value is still the safer habit, because a page no one links to is only found through its entry.

The build fails when:

- a listed entry's page returns `Error::NotFound`;
- a prerendered dynamic route has no pages at all, because nothing lists or links to it;
- a value cannot be a path segment: empty, or containing `/`.

In the server, a prerendered dynamic route serves the stored HTML for the values it rendered and renders any other value per request, as an ordinary page.

**Prior art.** Next.js has `generateStaticParams`, Astro `getStaticPaths`, and SvelteKit `entries` plus a crawler. Perk takes the last approach: a typed list in Rust, with the crawl as a backstop and a link checker.

[Parameter matchers](/docs/pages-and-routes/#parameter-matchers) apply to explicit entries and links the crawler discovers. For a route `(library)/book/[id=int].perk`, use digits for the `id` field in `Params`. The link `/book/42/` produces `book/42/index.html`. Group directories never appear in the output path.

## Links are checked

While crawling, Perk checks every link on every prerendered page:

- A link to a path no route, asset, public file or file route serves is a broken link.
- A link to `#anchor` on a prerendered page, its own included, must match an `id` on that page.
- Links to request-time pages are only checked for a matching route. External and protocol-relative links are not checked.
- A relative link is resolved from the page that contains it. `href="intro"` on `/docs` is `/docs/intro`.
- When `[build] base` is a prefix, that prefix is removed before the check. The HTML `App::build` writes still carries it.

`/docs/intro/` and `/docs/intro` are the same page. `App::build` fails on broken links and lists them all; `App::allow_broken_links(true)` turns them into warnings. `App::into_router` prints them as warnings, so a broken link never stops a server starting.

## Files that are not pages

A sitemap, a `robots.txt`, a feed or a search index is a file route: a function that returns bytes. `App::prerendered_file` renders it once, after the pages, so it can list them:

```rust
app.prerendered_file("/sitemap.xml", "application/xml", |f| async move {
    let urls: String = f.pages().iter().map(|u| format!("<url><loc>https://example.com{u}</loc></url>")).collect();
    Ok(format!("<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">{urls}</urlset>"))
})
```

`FileContext::pages` lists every prerendered page's URL, and `FileContext::state` is the application state. `App::file` registers the same kind of route rendered per request, with the request's context in `f.ctx`. Files that never change belong in [`public/`](/docs/project-structure/#public).

## A static site

To build a site that needs no server at all, set the output in `perk.toml`:

```toml
[build]
output = "static"
```

Every page is then prerendered, as if its root layout said `prerender = true`, and anything that needs a server is an error:

| Needs a server | Reported by |
| --- | --- |
| `export const prerender = false` | the compiler |
| a `load="client"` source | the compiler |
| a `<form method="post">` | the compiler |
| a form action (`App::action`) | `App::build` |
| a file route rendered per request (`App::file`) | `App::build` |

A static build writes no `__data.json`: nothing on a static site fetches it. Deploy the directory to any static host. GitHub Pages, Netlify, Cloudflare Pages and Vercel serve `404.html` for missing paths and `docs/intro/index.html` at `/docs/intro/`. perk-rs.com is built this way; its source is the `site` crate in the repository.

`perk new --static` writes this setting, a `public/` directory and a GitHub Pages workflow, and skips the server scaffold (no session store, no counter, no per-request page).

```toml
[build]
output = "static"
base = "/my-repo"   # or "" for relative URLs
```

`base` is how a project site served at `/my-repo/` finds its pages and `/_perk/assets/`. See [Deployment](/docs/deployment/#optional-export-static-files). Without it, the written HTML points at the domain root, which is what `perk serve` does and what a subdirectory host will not.

## Choosing what to prerender

| Prerender | Render per request |
| --- | --- |
| Articles, documentation, marketing pages | Account pages, dashboards |
| Pages whose data changes only on deploy | Pages showing data that changes between requests |
| Pages that should work from a static host or CDN | Pages with POST forms |

Prerendering and interactivity are independent. A prerendered page can still have `$state` and event handlers; the browser module and runtime are separate content-hashed assets, served with long-lived cache headers.
