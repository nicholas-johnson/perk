---
title: Roadmap
description: What the first milestone includes, what is not built yet, and the known limits of what exists.
section: Project
order: 702
---

Perk 0.3 is the first milestone of the [design proposal](/docs/design/). Its job was to prove the core model on two real pages: a static article that ships no JavaScript, and a personalised account page rendered by Rust with a small browser module. The four acceptance properties from the proposal are automated tests in `examples/account-demo/tests/acceptance.rs`.

This page lists what exists, what does not exist yet, and the rough edges in what does. It is the page other docs link to when they say "not available yet". It describes the code as it is; it is not a schedule.

## What exists today

| Area | Available in 0.3 |
| --- | --- |
| Pages | `.perk` files under `src/routes`, file-path routing, `index.perk`, nested directories, `layout.perk`, one `[param]` segment. A `.md` file is a page too: front matter and rendered Markdown in the layout's slot, with `page` and `pages` for that directory. A `.native.perk` file is the phone screen for the same path: checked, projected, and emitted as a widget document. No phone shell draws it yet |
| Components | `import Name from "$lib/….perk"` (or a relative `.perk` path), inlined into the page or layout, with required props and one `<slot />` |
| Template | Text, `{expr}`, static/bound/mixed attributes, `{#if}`/`{:else if}`/`{:else}`, `{#each list as item, i}`, comments |
| Expressions | Field reads, `.length`, literals, `!`, `&&`, `\|\|`, `===`, `!==`, `<`, `<=`, `>`, `>=`, evaluated with JavaScript semantics in Rust |
| Interactivity | `$state` with primitive literals, `on<event>` handlers with any JavaScript, page script code, delegated events |
| Updates | Block-level re-rendering with batched microtask updates |
| Data | `<DataSource>` with `load="server"` (concurrent, once per request) and `load="client"` (fetched once per page load, with Retry) |
| Handoff | A minimal, HTML-safe JSON payload with only the fields browser code reads |
| Server | `App` on axum, form actions, `Redirect`, typed `Error` responses, `Server-Timing` |
| Security | Server-side sessions with opaque cookies, session rotation at sign-in, file and Redis stores, automatic CSRF tokens, origin checks, cache headers for personalised pages. A `Perk-Client: native` post receives the same session id as a bearer token |
| Static output | `prerender = true` on a page or layout, dynamic routes with `App::entries`, a link-checking crawl, `[build] output = "static"`, `[build] base` for a subdirectory or relative URLs, `App::build(dir)`, `perk new --static` |
| Document head | `<head>` blocks and `<title>` anywhere, keyed and merged innermost-first, title templates, `<html />` and `<body />` attributes |
| Files | `public/`, file routes (`App::file`, `App::prerendered_file`), `404.perk` |
| Styling | One hashed stylesheet per page, scoped to the file that wrote it. `:global` and `perk.toml` `[build] css_scope = false` opt out |
| Diagnostics | Compile errors with file, line, column and a help line |

## Not built yet

These are absent from the code. Where a page in the docs mentions one, it links here.

### Phone screens

The authoring model and the data plane exist. See [Native screens](/docs/native-screens/). What does not exist yet:

- **A widget runtime.** The compiler emits a JSON document and a `State` struct. Nothing draws those widgets.
- **Android and iOS shells.** One `.native.perk` file is the screen for both. There is no SwiftUI target and no Compose target.

### Authoring

- **Directives.** No `bind:`, `class:`, `use:` or spread attributes.
- **More block types.** No `{#await}`, `{#key}`, or `{:else}` for empty `{#each}`. `{@html}` writes server-loaded data only.

### State and updates

- **Array and object state.** `$state` accepts string, number, boolean or `null` only, so `{#each}` over state is diagnosed.
- **Keyed lists and fine-grained patches.** An update re-renders a whole block, so focus and uncommitted input inside it are lost.
- **Handlers reading server-rendered loop items.** A handler inside a `{#each}` that Rust renders cannot read the loop item. This is diagnosed.

### Routing and data

- **More than one dynamic segment.** A route has at most one `[param]`. Rest parameters (`[...slug]`) and optional segments (`[[slug]]`) are rejected. A dynamic page is prerendered for the values `App::entries` lists. A Markdown file is a static page, not a `[param]`.
- **Structured source arguments.** Args are flat text values, as in a query string, and a page loads each source with one set of `args`.
- **Client refresh.** A client-loaded source loads again only when its `$state` arguments change, or with the Retry button after a failure. Page code cannot force a refetch.
- **JSON mutations and generated types.** Changes go through form actions; there are no JSON commands, and no TypeScript types for `__data.json`.
- **Renamed imports.** `import { account as acct } from "$sources"` is rejected.

### Server and operations

- **Cookie configuration.** The cookie name (`perk_session`), domain and lifetime are fixed. The idle timeout is configurable, and the Redis store (the `redis` feature) shares sessions between processes.
- **Custom error pages beyond 404.** `404.perk` replaces the not-found page; other errors use a fixed minimal template.
- **A real upstream client in the demo.** The demo's accounts service is an in-memory stand-in with latency and call counters. A real HTTP client would replace `examples/account-demo/src/upstream.rs` and nothing else.

### Tooling

- **More project templates.** `perk new` writes one starter app; there are no templates for, say, a blog or a signed-in dashboard. See [CLI](/docs/cli/).
- **Editor support.** No syntax highlighting or language server for `.perk` files.

## Known limits in what exists

These work, with constraints worth knowing:

- **Only top-level script statements are read.** The compiler tokenizes the whole `<script>`, but it reads only top-level `import` statements and `let x = $state(literal)` declarations. The rest is passed to the browser without being checked.
- **Shared component state.** A component's `$state` is merged into the page once, so two uses share it. Props have no defaults and no fields. The component tag does not take event handlers. See [Components](/docs/pages-and-routes/#components).
- **The state rewrite is not scope-aware.** A local variable or parameter with the same name as a state variable is rewritten too.
- **`&&` and `||` produce booleans** in templates, not operand values. See [Expressions](/docs/expressions/#and-return-booleans).
- **The module script is read, not run.** The compiler reads only `export const prerender = true | false` from it.
- **A layout and its page cannot import the same component.** The second import is an error; import it in one of them.
- **Forms on prerendered pages.** A `<form method="post">` on a prerendered page gets a build-time CSRF token that will not validate.
- **One `<style>` per page.** A second one silently replaces the first.
- **Delegated `stopPropagation`.** Stopping propagation in a Perk handler does not stop Perk handlers on ancestor elements.

## How this list changes

The proposal describes later milestones in prose; the items above are the gaps between it and the code today. If you want to help close one, read [Contributing](/docs/contributing/). If something you need is missing from both lists, the [FAQ](/docs/faq/) covers the most common questions about fit.
