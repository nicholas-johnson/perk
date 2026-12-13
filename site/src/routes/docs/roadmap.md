---
title: Roadmap
description: What the first milestone includes, what is not built yet, and the known limits of what exists.
section: Project
order: 702
---

Perk 0.3 is the first milestone of the [design proposal](/docs/design/). Its job was to prove the core model on two real pages: a static article that ships no JavaScript, and a personalised account page rendered by Rust with a small browser module. The four acceptance properties from the proposal are automated tests in `examples/account-demo/tests/acceptance.rs`.

This page lists what exists, what does not exist yet, and the rough edges in what does. It is the page other docs link to when they say "not available yet". It describes the code as it is; it is not a schedule.

## What exists today

| Area | Available in 0.5 |
| --- | --- |
| Pages | `.perk` files under `src/routes`, file-path routing, `index.perk`, nested directories, `layout.perk`, several `[param]` segments, a rest segment (`[...path]`, one or more segments, must be last), and optional segments (`[[slug]]`, a missing name is `""`). A `.md` file is a page too: front matter and rendered Markdown in the layout's slot, with `page` and `pages` for that directory. A `.native.perk` file is the phone screen for the same path |
| Components | `import Name from "$lib/….perk"` (or a relative `.perk` path), inlined into the page or layout, with required props and one `<slot />`. The first use on a page keeps its `$state` names; later uses on that page get their own. A top-level `let name = "…"` is a default prop. An event on the tag lands on the root element. A prop is still one value (no fields) |
| Template | Text, `{expr}`, static/bound/mixed attributes, `{#if}`/`{:else if}`/`{:else}`, `{#each list as item, i}`, a keyed `{#each list as item (key)}`, comments. A keyed `{#each}` restores focus after the block is replaced |
| Expressions | Field reads, `.length`, literals, `!`, `&&`, `\|\|`, `===`, `!==`, `<`, `<=`, `>`, `>=`, evaluated with JavaScript semantics in Rust |
| Interactivity | `$state` literals: string, number, boolean, `null`, array, or object. `on<event>` handlers with any JavaScript, page script code, delegated events. `export const navigate = true` swaps `[data-perk-outlet]` or `main`. Bare imports and `.ts` / `.tsx` files bundle with esbuild when that program is on `PATH`. The server does not run the bundle |
| Updates | Block-level re-rendering with batched microtask updates. `reload("source")` refetches and keeps the previous rows |
| Data | `<DataSource>` with `load="server"` (concurrent, once per request) and `load="client"` (fetched once per page load, with Retry) |
| Handoff | A minimal, HTML-safe JSON payload with only the fields browser code reads |
| Server | `App` on axum, form actions, `Redirect`, typed `Error` responses, `Server-Timing`. `App::host_name` and `perk::by_host` dispatch by host. Multipart bodies up to 8 MiB. `Outcome::Invalid` re-renders the posting page with feedback and values. A `Perk-Client: native` post of an invalid form gets JSON. `App::websocket` and `App::command` exist. A socket sees sign-out when its handler is reading through `LiveSocket::recv` |
| Security | Server-side sessions with opaque cookies, session rotation at sign-in, file and Redis stores, automatic CSRF tokens, origin checks, cache headers for personalised pages. `[sessions]` sets the cookie name, domain, lifetime, and extra named cookies. A string bag (`ctx.insert` / `ctx.get`). `ctx.logout_user` deletes every session for that user. A `Perk-Client: native` post receives the same session id as a bearer token |
| Phone | A `.native.perk` screen is drawn by a real app on iOS and on Android. `perk native run ios` and `perk native run android` build a debug app, open it in a simulator or an emulator, and redraw it when a screen is saved. `perk native build` makes the signed `.ipa` and `.aab` the stores take. Every widget is a SwiftUI or Jetpack Compose view, with navigation, data sources, actions, a session token in the Keychain or the Keystore, and `[native] min_version` to turn old apps away. One set of test vectors holds the two runtimes to the same behaviour |
| Static output | `prerender = true` on a page or layout, dynamic routes with `App::entries`, a link-checking crawl, `[build] output = "static"`, `[build] base` for a subdirectory or relative URLs, `App::build(dir)`, `perk new --static` |
| Document head | `<head>` blocks and `<title>` anywhere, keyed and merged innermost-first, title templates, `<html />` and `<body />` attributes |
| Files | `public/`, file routes (`App::file`, `App::prerendered_file`), `404.perk` |
| Styling | One hashed stylesheet per page, scoped to the file that wrote it. `:global` and `perk.toml` `[build] css_scope = false` opt out |
| Diagnostics | Compile errors with file, line, column and a help line |

## Not built yet

These are absent from the code. Where a page in the docs mentions one, it links here.

### Phone apps

The apps run. See [Native screens](/docs/native-screens/) and the [phone app tutorial](/tutorials/phone-app/). What they do not have:

- **Push notifications and universal links.** A link to the site opens the browser, not the app.
- **File uploads, purchases, the camera, and other device features.** A screen has nine widgets, and there is no way to add Swift or Kotlin of your own beside them.
- **Tablet layouts.** The iOS app is an iPhone app, in portrait, and neither app lays a screen out differently on a large display.
- **Offline writes.** An action needs the server.
- **Screens over the air.** Screens ship inside the app, so a changed screen is a new release.
- **Store upload.** `perk native build` stops at the signed file. Uploading it is by hand.

### Authoring

- **Directives.** No `bind:`, `class:`, `use:` or spread attributes.
- **More block types.** No `{#await}`, `{#key}`, or `{:else}` for empty `{#each}`. `{@html}` writes server-loaded data only.

### State and updates

- **Fine-grained patches.** An update still re-renders a whole block. A keyed `{#each}` restores focus and the selection on the matching control.
- **Handlers reading server-rendered loop items.** A handler inside a `{#each}` that Rust renders cannot read the loop item. This is diagnosed.

### Routing and data

- **Structured source arguments stay flat text.**
- **No generated TypeScript types for `__data.json`.** `import { account as acct } from "$sources"` is rejected.

A route can take several `[param]` segments, a rest segment (`[...path]`, one or more segments, must be last), and optional segments (`[[slug]]`, a missing name is `""`). A page can call `reload("source")`, and `App::command` accepts a JSON body.

### Server and operations

- **Custom error pages beyond 404.** `404.perk` replaces the not-found page; other errors use a fixed minimal template.
- **A real upstream client in the demo.** The demo's accounts service is an in-memory stand-in with latency and call counters. A real HTTP client would replace `examples/account-demo/src/upstream.rs` and nothing else.

### Tooling

- **More project templates.** `perk new` writes one starter app; there are no templates for, say, a blog or a signed-in dashboard. See [CLI](/docs/cli/).
- **Editor support.** No editor or language server for `.perk` files.

## Known limits in what exists

These work, with constraints worth knowing:

- **Only top-level script statements are read.** The compiler tokenizes the whole `<script>`, but it reads only top-level `import` statements and `let x = $state(literal)` declarations. The rest is passed to the browser without being checked.
- **Component props have no fields.** Pass `name={data.name}`. The first use of a component keeps its `$state` names; further uses on the page get their own. A `let name = "…"` is a default prop, and an event on the tag lands on the root element. See [Components](/docs/pages-and-routes/#components).
- **The state rewrite is not scope-aware.** A local variable or parameter with the same name as a state variable is rewritten too.
- **`&&` and `||` produce booleans** in templates. See [Expressions](/docs/expressions/#and-return-booleans).
- **The module script is read, not run.** The compiler reads `export const prerender` and `export const navigate` from it.
- **A layout and its page cannot import the same component.** The second import is an error; import it in one of them.
- **Forms on prerendered pages.** A `<form method="post">` on a prerendered page gets a build-time CSRF token that will not validate.
- **One `<style>` per page.** A second one silently replaces the first.
- **Delegated `stopPropagation`.** Stopping propagation in a Perk handler does not stop Perk handlers on ancestor elements.

## How this list changes

The proposal describes later milestones in prose; the items above are the gaps between it and the code today. If you want to help close one, read [Contributing](/docs/contributing/). If something you need is missing from both lists, the [FAQ](/docs/faq/) covers the most common questions about fit.
