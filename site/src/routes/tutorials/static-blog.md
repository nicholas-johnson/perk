---
title: A static blog
description: Start from perk new --static, prerender every page with output = "static", and publish dist/ with the Pages workflow the scaffold writes.
order: 7
level: Beginner
duration: 25 min
---

## What you'll build

A small blog with a post list, two posts and an about page. Every page is prerendered: rendered once, when you build, instead of on each request. `perk new --static` already sets that up. You'll replace its sample pages with the blog, write `dist/`, and serve that folder with a plain static file server. No Rust process needs to run in production.

The post list comes from a data source, so you'll also see that prerendered pages can still load data, as long as the data doesn't depend on who's asking.

## Prerequisites

- [Your first page](/tutorials/your-first-page/), for how a Perk page is put together.
- [Loading data on the server](/tutorials/server-data/), for sources.
- Python 3 for the static server in Step 6. Any static file server works.

## Step 1: Create the project

```bash
perk new blog --static
cd blog
```

That writes a site rather than a server:

- `perk.toml` sets `output = "static"`, so every page is prerendered. You do not add `export const prerender = true` to each file.
- `public/` holds files copied into the build as they are. The favicon is already there.
- `.github/workflows/pages.yml` builds `dist/` and deploys it to GitHub Pages.
- `src/main.rs` already has `build`, which calls `App::build`.

`perk dev` still previews the site at `http://127.0.0.1:3000`. The pages it serves use root paths (`/about`). The files in `dist/` do too, until you set `[build] base` in Step 7.

## Step 2: Keep the post list in AppState

Replace `src/lib.rs`. Keep the `app(secure_cookies)` signature: `src/main.rs` calls it that way.

```rust title=src/lib.rs
//! blog: a prerendered site.

pub mod sources;

/// The routes `build.rs` compiled from `src/routes/**/*.perk`.
pub mod generated {
    include!(concat!(env!("OUT_DIR"), "/perk_generated.rs"));
}

pub struct Post {
    pub slug: &'static str,
    pub title: &'static str,
    pub date: &'static str,
    pub summary: &'static str,
}

pub struct AppState {
    pub posts: Vec<Post>,
}

pub fn app(secure_cookies: bool) -> perk::App<AppState> {
    let state = AppState {
        posts: vec![
            Post {
                slug: "second-post",
                title: "Prerendering in one line",
                date: "2026-11-20",
                summary: "Why output = \"static\" is all it takes.",
            },
            Post {
                slug: "hello-world",
                title: "Hello, world",
                date: "2026-11-12",
                summary: "The first post on a site with no JavaScript.",
            },
        ],
    };
    perk::App::new(generated::manifest(), state).secure_cookies(secure_cookies)
}
```

The list is the blog's index: titles, dates and summaries, newest first. The posts themselves are pages, which you'll write in Step 4.

## Step 3: A source for the index

Replace `src/sources.rs`:

```rust title=src/sources.rs
//! Data sources. These run at build time for prerendered pages, so they read
//! only application state, never the session.

use perk::Error;
use serde::Serialize;

type Ctx = perk::RequestContext<crate::AppState>;

#[derive(Serialize)]
pub struct PostListView {
    pub posts: Vec<PostSummary>,
}

#[derive(Serialize)]
pub struct PostSummary {
    pub href: String,
    pub title: String,
    pub date: String,
    pub summary: String,
}

pub async fn posts(ctx: &Ctx) -> Result<PostListView, Error> {
    Ok(PostListView {
        posts: ctx
            .posts
            .iter()
            .map(|p| PostSummary {
                href: format!("/posts/{}", p.slug),
                title: p.title.to_owned(),
                date: p.date.to_owned(),
                summary: p.summary.to_owned(),
            })
            .collect(),
    })
}
```

The resolver builds each post's URL as a root path (`/posts/hello-world`). `App::build` rewrites it if you set `base`. The template can't join strings, so the URL is a field.

## Step 4: Write the pages

`output = "static"` prerenders every page. Delete `src/routes/about.perk` from the scaffold only if you are about to replace it; you are. Replace `src/routes/index.perk` and `src/routes/about.perk`, and add the two posts. Edit `src/routes/layout.perk` so the nav reads My blog and About:

```perk partial title=layout.perk
<nav><a href="/">My blog</a> <a href="/about">About</a></nav>
<main>
  <slot />
</main>
```

Keep the favicon `<link>` and the `<style>` block the scaffold wrote, if you want them.

```perk title=index.perk
<script>
  import { posts } from "$sources";
</script>

<title>My blog</title>

<h1>Posts</h1>
<DataSource source={posts} load="server" let:data>
  {#each data.posts as post}
    <article>
      <h2><a href={post.href}>{post.title}</a></h2>
      <p><time datetime={post.date}>{post.date}</time> · {post.summary}</p>
    </article>
  {/each}
</DataSource>

<style>
  body { font-family: Georgia, serif; max-width: 38rem; margin: 3rem auto; padding: 0 1rem; line-height: 1.6; }
  time { color: #777; }
</style>
```

There is no `export const prerender = true`. That line is for a mixed app, where some pages render per request and others do not. A static site prerenders all of them.

This tutorial gives each post its own file. The folder becomes part of the URL: `src/routes/posts/hello-world.perk` is served at `/posts/hello-world`. One `[slug]` segment is also available; see [Pages and routes](/docs/pages-and-routes/#one-dynamic-segment).

```perk title=posts/hello-world.perk
<title>Hello, world · My blog</title>

<article>
  <h1>Hello, world</h1>
  <p><time datetime="2026-11-12">2026-11-12</time></p>
  <p>This is the first post. It was rendered to HTML once, at build time, by a Rust function the compiler generated from this file.</p>
  <p>It has no state and no event handlers, so the page loads no JavaScript at all.</p>
</article>
```

```perk title=posts/second-post.perk
<title>Prerendering in one line · My blog</title>

<article>
  <h1>Prerendering in one line</h1>
  <p><time datetime="2026-11-20">2026-11-20</time></p>
  <p>A site becomes static when <code>perk.toml</code> says <code>output = "static"</code>.</p>
  <p><code>perk build</code> writes every page to a file. Nothing in production has to run the Rust binary.</p>
</article>
```

`src/routes/about.perk` shows that prerendered doesn't mean the page can't respond. This page has a toggle:

```perk title=about.perk
<script>
  let showMore = $state(false);
</script>

<title>About · My blog</title>

<h1>About</h1>
<p>A small blog built with Perk.</p>
<button onclick={() => showMore = !showMore}>
  {#if showMore}Less{:else}More{/if}
</button>
{#if showMore}
  <p>This paragraph is rendered in the browser. The page is still prerendered; only this toggle needs JavaScript.</p>
{/if}
```

## Step 5: Build the site

`src/main.rs` already builds. From the project directory:

```bash
cargo run -- build dist
```

or, once the app is installed, `perk build`. You should see `index.html`, `about/index.html`, `posts/hello-world/index.html`, `posts/second-post/index.html`, `favicon.svg`, and the CSS and JavaScript under `_perk/assets/`. The hashes come from the file contents, so yours will differ.

Each route `/x/y` becomes `x/y/index.html`, so any static host can serve it at a clean URL. There is no `__data.json`. A static site has nothing that fetches page data after the build; the posts were read while the HTML was written.

Open `dist/posts/hello-world/index.html` in an editor. It's the finished page: no `<script>` tag, a stylesheet link, and your text. `dist/about/index.html` has a `<script type="module">` for the toggle, and the module and shared runtime are in `_perk/assets/`.

The links in that HTML are still root paths (`/about`, `/_perk/assets/…`). Step 7 changes them when the host is not the root of a domain.

## Step 6: Serve the output

Any static file server will do. Python ships one:

```bash
python3 -m http.server 8000 --directory dist
```

Open [http://127.0.0.1:8000/](http://127.0.0.1:8000/). Click through to a post and to **About**, and try the **More** button. Everything works with no Rust process running. When you follow a link to `/posts/hello-world`, Python redirects to `/posts/hello-world/` and serves `index.html`. Most static hosts behave the same way.

You can also run `perk dev` and visit [http://127.0.0.1:3000/](http://127.0.0.1:3000/). Prerendered routes are rendered once when the server starts, held in memory, and served with `Cache-Control: public, max-age=300`.

## Step 7: Put the site in a subdirectory

A GitHub project site is served at `/<repo>/`, not at `/`. Root paths 404 there. In `perk.toml`:

```toml
[build]
output = "static"
base = "/blog"
```

Build again. `/posts/hello-world` is written as `/blog/posts/hello-world`, and the stylesheet is `/blog/_perk/assets/….css`. The files on disk stay at `dist/posts/hello-world/index.html` and `dist/_perk/assets/`. Upload `dist/` as the site root; the host adds `/blog`.

`base = ""` writes relative URLs instead (`posts/hello-world/` from the home page, `../../_perk/assets/….css` from a post). The same `dist/` then works at `/` and under a repository name. `404.html` is the exception: a host that serves it at the missing URL resolves those relative links from the wrong place. A prefix does not have that problem.

The link checker strips `base` before it decides a link is broken, and it resolves a relative link from the page that contains it. `.github/workflows/pages.yml` publishes `dist/` on every push to `main`. For a project site, set `base` before the first deploy.

`perk dev` ignores `base`. It keeps serving `/` so you can preview without the prefix.

## Step 8: Know what can't be prerendered

A prerendered page is rendered once, for nobody in particular. Anything that depends on the visitor won't work. Perk enforces that. Make the `posts` resolver call `ctx.require_user()?;` and run `cargo run -- build dist`. The build stops because a prerendered route read the session. Remove the `require_user` line before you continue.

`output = "static"` also rejects, at compile time, a `load="client"` source and a `<form method="post">`. Both need a server after the files are written. In a mixed app, where `output` stays `"server"`, a form on a prerendered page is not a compile error yet, but its CSRF token was baked in at build time and every submission fails with "This form has expired".

Some other good rules of thumb:

- Prerender pages whose content changes when you deploy, not when your data changes.
- Pages that need fresh data, a signed-in user, or a form should be rendered per request. In a mixed app, `build` writes only the prerendered pages and the assets. The other routes still need the server.

## What just happened

`output = "static"` is read when the app is compiled. Every page is prerendered, as if its layout said `export const prerender = true`, and a page that needs a server is an error. From there:

- **`App::build`** calls each page's `render` with a special build-time request context. That context has your `AppState` but no request and no session, which is why resolvers can read `ctx.posts` and why `require_user` fails loudly. `[build] base` then rewrites root paths in the HTML it writes.
- **`perk dev`** does the same rendering at startup and serves the stored HTML from `/`, with root paths, so you can click around before you deploy.
- **JavaScript is still per page.** The index and posts ship none. The about page ships its module and the shared runtime, exactly as a request-time page would.

## Next steps

- [Prerendering](/docs/prerendering/) is the full reference for `output = "static"`, `base`, and `App::build`.
- [Deployment](/docs/deployment/#optional-export-static-files) is the short version of the subdirectory problem.
- [Caching](/docs/caching/) explains the `Cache-Control` header each kind of response gets.
- [Testing your app](/tutorials/testing-your-app/) shows how to assert that a page is prerendered and ships no JavaScript.
