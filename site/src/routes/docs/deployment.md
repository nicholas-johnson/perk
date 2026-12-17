---
title: Deployment
description: Ship a Perk app as one binary behind a TLS reverse proxy, with the settings and limits that matter in production.
section: Guides
order: 503
---

A Perk app deploys as a single native binary. It contains every compiled page, the browser modules, the runtime and the stylesheets, and it serves them over plain HTTP with axum. Put it behind a reverse proxy that terminates TLS, keep secure cookies on, and choose a session store for your instance count. This guide covers each of those, plus the optional static export.

There are no hosting integrations or deploy commands. Anything that can run a Linux binary and forward HTTP to it can run a Perk app.

## What you ship

```bash
cargo build --release
```

The release binary is all you need. At build time, `build.rs` compiled the pages into Rust and the generated code embeds every asset with `include_str!`, so nothing from `target/` or `OUT_DIR` is read at run time. When the binary starts and calls [`App::into_router`](/docs/runtime-api/#app), it renders every prerendered route once and keeps the HTML in memory.

Build on the same platform you deploy to, or cross-compile as you would for any Rust program. The build machine needs access to crates.io, or to a mirror or vendored copy of your dependencies, the first time it fetches them.

### Configuration

The app's [`perk.toml`](/docs/configuration/) is built into the binary, so the server needs no file beside it. Override its `[server]` and `[sessions]` keys with environment variables named `PERK_<SECTION>_<KEY>`: `PERK_SERVER_ADDR=0.0.0.0:8080`, `PERK_SERVER_SECURE_COOKIES=true`, `PERK_SERVER_UPLOAD_LIMIT=33554432`, `PERK_SESSIONS_PATH=/var/lib/members/sessions.json`. `PERK_CONFIG` names a whole file to read instead. Anything else, such as upstream URLs and credentials, your `main` reads however you like. The [CLI page](/docs/cli/#the-app-s-own-serve-and-build) has a complete `main.rs` to start from.

## Behind a reverse proxy

The server speaks plain HTTP/1.1 through `axum::serve`. Terminate TLS in a reverse proxy or load balancer and forward requests to the app over a private interface, for example `127.0.0.1:3000`.

### Preserve the Host header

Form actions check that the request's `Origin` header matches its `Host` header, as `http://{host}` or `https://{host}`. If your proxy rewrites `Host` to the upstream address, every form post from a real browser fails with **403** "You don't have access to this.", because the browser's `Origin` is your public domain. Forward the original host. In nginx, for example:

```text
location / {
    proxy_pass http://127.0.0.1:3000;
    proxy_set_header Host $host;
}
```

The app does not read `X-Forwarded-Host`, `X-Forwarded-Proto` or `Forwarded`. Only `Host` matters. If your public URL includes a non-default port, `Host` must include it too, since `Origin` does.

### Keep secure cookies on

`App::new` sets `secure_cookies(true)` by default, so the `perk_session` cookie is sent as:

```text
perk_session=<id>; Path=/; HttpOnly; SameSite=Lax; Secure
```

Leave it on in production. The app never sees TLS itself, so it cannot tell whether the visitor used HTTPS; you are promising that it did. Turn it off only for local development over plain HTTP.

> [!WARNING]
> The account demo's `serve` command turns `Secure` off whenever the listen address starts with `127.0.0.1`. That is convenient locally, but it is wrong behind a proxy that forwards to a loopback address. In your own `main`, decide `secure_cookies` from an explicit setting, not from the bind address.

### Compression, logging and limits

The router adds none of these. Configure them in the proxy, or add axum or tower middleware to the router returned by `into_router` before you serve it:

- **Compression.** Responses are not compressed. Use `perk routes` to check [JavaScript and gzip estimates per route](/docs/performance/#javascript-per-route).
- **Access logs.** The app logs nothing per request. It prints `perk: upstream error: …` or `perk: internal error: …` to stderr when a page, source or action fails with `Upstream` or `Internal`; other errors are not logged.
- **Request size limits and timeouts.** Not configured by Perk.
- **Graceful shutdown.** The demo calls `axum::serve(listener, router)` without a shutdown signal. Add axum's `with_graceful_shutdown` in your own `main` if in-flight requests should finish.

There is no built-in health check endpoint. A prerendered route such as `/` is cheap to probe, because it is served from memory.

## Choose a session store

Give the app a session file so a restart keeps signed-in visitors:

```toml
[sessions]
store = "file"
path = "/var/lib/members/sessions.json"
```

or `PERK_SESSIONS_STORE=file PERK_SESSIONS_PATH=/var/lib/members/sessions.json` at start-up, or `.session_store(perk::SessionStore::persistent(..))` in code. The account demo's `perk.toml` uses `sessions.json` in the working directory. With `store = "memory"` (the default) and no `session_store`, a restart signs everyone out.

- **One instance only.** The file has no lock. A second process using the same path can overwrite the first process's sessions. Do not run replicas behind a load balancer.
- **A restart keeps the session** when the new process opens the same file. The cookie, the user id and the CSRF token still match, so a form loaded before the restart still posts. The idle clock is stored too: a session unused for 12 hours is expired whether or not the process restarted.
- **The file grows with sessions.** A session is created at sign-in, and also for an anonymous visitor the first time a request-time page renders a `<form method="post">`, because the form needs a CSRF token. Expired sessions (12 hours idle) are removed only when that id is presented again.

For multiple instances, enable the `redis` feature and point every replica at the same [Redis session store](/docs/sessions/#sharing-sessions-with-redis).

## Caching and CDNs

The app sets `Cache-Control` on every response, so a CDN in front of it can follow the headers:

| Response | `Cache-Control` | Notes |
|---|---|---|
| Prerendered page | `public, max-age=300` | Safe to cache at the edge. |
| Request-time page that read the session | `private, no-store` | Also `Vary: Cookie`. Must not be cached by a shared cache. |
| Request-time page that did not | `no-cache` | Caches must revalidate; the app has no validators, so in practice it re-renders. |
| `{page}/__data.json` | `private, no-store` | Always personalised. A prerendered page's static file is `public, max-age=300`. |
| `/_perk/assets/…` | `public, max-age=31536000, immutable` | Names change when contents do. |
| Redirects and error pages | `no-store` | |

Make sure your CDN forwards the `Cookie` header to the app and respects `private` and `no-store`; otherwise one visitor's account page could be served to another. See [Caching](/docs/caching/).

## Optional: export static files

[`App::build`](/docs/runtime-api/#app) writes every prerendered page and every asset to a directory:

```text
dist/index.html
dist/article/index.html
dist/snapshot/__data.json
dist/_perk/assets/account.a8714854.js
dist/_perk/assets/runtime.70c435b7.js
dist/_perk/assets/article.2886a9f3.css
…
```

A prerendered page that loads sources also gets a `__data.json` next to its `index.html`. Use it when you want a web server or CDN to serve the public pages and assets without touching the binary. Serve the assets with a long cache lifetime. Their names change when their contents do.

`perk serve` links every page and asset from the root: `/guide`, `/_perk/assets/…`, `/favicon.svg`. That is right for the running server and for a folder served at the root of a domain. It 404s when the folder is mounted in a subdirectory, such as a GitHub project site at `/my-repo/`.

Set `[build] base` and `App::build` rewrites those root paths in the HTML it writes. The files on disk stay where they are (`dist/_perk/assets/…`, `dist/guide/index.html`).

```toml
[build]
output = "static"
base = "/my-repo"
```

`base = "/my-repo"` prefixes every root path, so a link to `/guide` is written `/my-repo/guide` and a stylesheet is `/my-repo/_perk/assets/….css`. `base = ""` writes a URL relative to each page (`../guide/`, `../../_perk/assets/….css`), so the same `dist/` works at `/` and under a repository name. Leave `base` unset for `perk serve` and for a site at the domain root.

Write links in pages as root paths (`href="/guide"`). The base is applied when the files are written, and the link checker strips it again before deciding a link is broken. A relative link you wrote yourself is resolved from the page that contains it.

`404.html` is the awkward file. A prefix still works, because the URLs are absolute. With `base = ""`, its links are relative to the site root, and a host that serves `404.html` at the missing URL (GitHub Pages does) resolves them from that URL instead. Use a prefix when that matters.

`perk new --static` writes `output = "static"`, a `public/` directory and a GitHub Pages workflow. Set `base` in that project's `perk.toml` before the first deploy to a project site.

Request-time pages, their `__data.json`, requests with `?__only=` (client loads) and form actions are not in the export. Route those paths to the running binary. If every page in your app is prerendered and has no forms, the export is a complete static site.

> [!IMPORTANT]
> A prerendered page renders without a request, so it has no session. A `<form method="post">` on one is a compile error: the CSRF token would belong to no real session. Leave such pages request-time, as the demo does with `/login`.

## Checklist

- [ ] `cargo build --release` on the target platform.
- [ ] `secure_cookies(true)` (the default), set explicitly in your `main`.
- [ ] TLS terminated at the proxy, `Host` forwarded unchanged.
- [ ] One instance with a persistent session file, or replicas sharing Redis.
- [ ] Compression and access logging configured in the proxy or middleware.
- [ ] CDN, if any, respects `private`, `no-store` and `Vary: Cookie`.
- [ ] No session reads or `POST` forms on prerendered pages.
- [ ] Upstream service URLs and credentials read by your own code, never placed in a view.

## Optional asset caching

```toml
[build]
service_worker = true
```

The default is off. Enable this setting to register a worker on production pages. Serve `perk-sw.js` from the deployment root over HTTPS or localhost with revalidation. It checks the SHA-256 digest of every generated asset before caching. It excludes pages, application data, non-versioned public files, credentials and requests with extra query parameters.

The browser emits a `perk:update` event on `window` when a new worker is waiting. Let users finish edits before closing the old tabs. The next worker clears obsolete asset caches for that scope on activation. A server-only change that leaves the worker and assets unchanged does not trigger an update.

For Rust behind Apache, use `ProxyPreserveHost On` to preserve the original host for form origin checks. Disable buffering when streaming.
