---
title: How it works
description: The build pipeline and request lifecycle end to end, from build.rs to a click in the browser.
section: Start here
order: 105
---

This page follows one page through its whole life: compiled by `build.rs`, registered as a route, rendered by Rust for a request, adopted by the browser, and updated after a click. You do not need any of this to write pages, but it makes the rules in the rest of the docs feel less arbitrary.

We will use this page as the running example:

```perk title=account.perk
<script>
  import { account, activity } from "$sources";
  let editing = $state(false);
  let showActivity = $state(false);
</script>

<title>Your account</title>

<DataSource source={account} load="server" let:data>
  <h1>Hello, {data.displayName}</h1>
  <button onclick={() => editing = !editing}>Edit profile</button>
  {#if editing}
    <form method="post" action="/account/profile">
      <input name="name" value={data.displayName} />
      <button>Save</button>
    </form>
  {/if}
</DataSource>

<button onclick={() => showActivity = true}>Show recent activity</button>
{#if showActivity}
  <DataSource source={activity} load="client" let:data>
    {#each data.items as item}
      <p>{item.description}</p>
    {/each}
  </DataSource>
{/if}
```

## At build time

### 1. Parse

`build.rs` calls `perk_compiler::build_script()`, which finds every `.perk` file under `src/routes` and parses each one into:

- the **page script**: `import { … } from "$sources"` lines, `import Name from "$lib/….perk"` lines, `let x = $state(initial)` lines, and whatever JavaScript is left over;
- the **module script** (`<script context="module">`), which is only checked for `export const prerender = true`;
- the **stylesheet** from `<style>`;
- the **head**: each `<title>` and `<head>` block is rendered where it stands, into the page's `Head` rather than the body;
- the **template**: a tree of text, elements, `{expr}`, `{#if}`, `{#each}`, `<DataSource>` and imported component tags.

A component import is inlined before the compiler looks for blocks, the same way a layout is inlined. See [Components](/docs/pages-and-routes/#components).

Template expressions are parsed by a deliberately small expression parser. A call like `formatDate(x)` fails here, with a diagnostic pointing at the exact column. See [Expressions](/docs/expressions/).

### 2. Find the blocks

The compiler then walks the tree and asks, for each node: *can this change after the page loads?* A node can change if its own expressions read `$state`, or if it is a `<DataSource load="client">`. Such a node becomes a **block**.

In the example there are three blocks: `{#if editing}`, `{#if showActivity}`, and the client-loaded `<DataSource>` nested inside it. Everything else, including the greeting, is static once rendered. See [Blocks and updates](/docs/blocks-and-updates/).

### 3. Generate two renderers from one tree

The same tree is walked twice.

The **Rust walk** produces an `async fn render(ctx, param)` that:

1. starts every `load="server"` source at once with `try_join!`, so independent reads run concurrently and each source is called once per request;
2. writes static HTML with `push_str`, coalescing adjacent literals into single writes;
3. evaluates each `{expr}` through `perk::js::Val`, which follows JavaScript's rules for truthiness, equality and number formatting, and escapes the result;
4. wraps each block's initial HTML in `<!--perk:bN-->` … `<!--/perk:bN-->` comment markers;
5. builds the handoff payload, if one is needed, and wraps everything in the HTML document.

The **JavaScript walk** produces, for each block, a function that returns the block's HTML as a string, plus its list of state dependencies. Event handlers are collected into a table and the set of event types the page uses is recorded.

### 4. Decide what crosses to the browser

A block the browser may re-render might read server data: in the example, the form inside `{#if editing}` reads `data.displayName`. The browser has no way to call the `account` resolver (it is server-only), so the compiler records which fields of which source each browser-rendered block or handler reads. Only those fields are serialized into the page. Here that is:

```json
{"s":{"account":{"displayName":"Alice Liddell"}}}
```

Any other field on the view, and anything the resolver read upstream, stays on the server. If a block reads the whole binding (`data` with no field), the whole view is sent. The page's `__data.json` is projected the same way, to the fields any template on the page reads. See [The handoff payload](/docs/handoff-payload/).

### 5. Write the outputs

For the whole app, the compiler writes one Rust file, `perk_generated.rs`, into `OUT_DIR`, plus content-hashed assets: a module per interactive page, shared modules for the features each page uses, and a stylesheet per page with a `<style>`. Pages that need no browser code get **no module and no `<script>` tag**.

The generated file ends with `manifest()`, which returns a `perk::Manifest`: the routes, the embedded assets, the list of sources some page loads in the browser, and a dispatcher that calls those sources by name. See [Generated code](/docs/generated-code/).

## At startup

Your `main` calls `App::new(manifest(), state)` and then `into_router()`. That:

1. renders every route marked `prerender` once, with a context that has no request and no session;
2. registers the endpoints below on an `axum::Router`;
3. adds a fallback that redirects a trailing slash and otherwise returns `404.perk`, or a plain 404 page.

| Endpoint | Method | Registered when | Caching |
| --- | --- | --- | --- |
| Each page path, e.g. `/account` | GET | Always | Prerendered: `public, max-age=300`. Otherwise `private, no-store` with `Vary: Cookie` if the render touched the session, else `no-cache`. |
| Each page path plus `/__data.json`, e.g. `/account/__data.json` | GET | The page loads at least one source | `private, no-store`; a prerendered page's static file is `public, max-age=300` |
| Each action path | POST | You called `.action(path, f)` | `no-store` redirect |
| `/_perk/assets/<file>` | GET | One per asset | `public, max-age=31536000, immutable` |

A page's data endpoint runs only that page's sources, and returns only the fields its templates read. In the example, `/account/__data.json` returns `{"s":{"account":{"displayName":"…"}}}`, the data the HTML was rendered from, and `/account/__data.json?__only=activity` is what the browser fetches for the feed. The account's `email` is in neither, because no template reads it. See [The data endpoint](/docs/data-sources/#the-data-endpoint).

## During a request

For `GET /account`:

1. **Context.** The router reads the `perk_session` cookie and builds a `RequestContext` that holds your `AppState`, the session (if any), and a flag that records whether anything read the session.
2. **Sources.** `render` calls `crate::sources::account(&ctx)`. The resolver calls `ctx.require_user()`. If nobody is signed in, that returns `Error::Unauthorized` and the page responds with a `303` redirect to `/login?next=/account`. Other errors render a small error page with the right status; see [Errors](/docs/errors/).
3. **HTML.** With the data in hand, the renderer writes the page. The `<h1>` contains `Hello, Alice Liddell` as plain text. Because the `{#if editing}` block contains a `<form method="post">`, the browser may need to render that form itself, so the CSRF token is included in the payload as well as in any server-rendered form.
4. **Document.** `perk::document_with()` wraps the body: doctype, charset and viewport meta, the title and head tags the page kept, the stylesheet link, a `modulepreload` hint, the payload in `<script type="application/json" id="perk-payload">`, and the module `<script>`.
5. **Headers.** The response gets `Server-Timing: sources;dur=…, render;dur=…`, separating the time spent waiting on resolvers from the time spent producing HTML, plus the cache headers from the table above.

## In the browser

The visitor can read the page as soon as the HTML arrives. Then the page module loads. It:

1. imports the shared runtime and creates the reactive state object, `$s`, from the initial values in the page script;
2. runs any leftover page script code;
3. calls `start()`, which parses the payload, attaches one listener per event type to `document` (event delegation), and walks the DOM for `<!--perk:…-->` markers to adopt the server-rendered blocks;
4. starts fetching any client-loaded source whose block is already visible.

Attaching handlers makes no network requests. Server data the browser needs is already in the payload.

## After a click

When the visitor clicks **Edit profile**:

1. The delegated `click` listener finds `data-perk-on="click:h0"` on the button and calls the handler. Its body was compiled from `editing = !editing` to `$s.editing = !$s.editing`.
2. Assigning to `$s.editing` schedules an update in a microtask. Several assignments in one handler are batched into a single update.
3. The runtime re-renders every block whose dependencies include `editing`. For each one, it builds the new HTML string, parses it in a `<template>`, and patches compatible nodes between the block's markers.
4. The form appears, with `value` filled from the payload's `displayName` and a hidden `_csrf` field from the payload's token.

When the visitor clicks **Show recent activity**, the `{#if showActivity}` block renders the client `<DataSource>`. It shows a `.perk-loading` placeholder and fetches `/account/__data.json?__only=activity` once. The endpoint runs the same resolver with the same session cookie. When the JSON arrives, the block re-renders with the list. If the request fails, the block shows a `.perk-error` message with a Retry button. See [Loading in the browser](/docs/client-loading/).

## Submitting the form

The form posts to `/account/profile`. Before your action runs, the framework checks the `Origin` header against `Host`, refuses cross-site requests, and compares the `_csrf` field with the session's token in constant time. Your action updates the upstream service and returns `Redirect::to("/account")`, which becomes a `303 See Other`. The browser loads `/account` again and Rust renders the new name. See [Form actions](/docs/form-actions/) and [Security](/docs/security/).

## A second view of the same route

`account.native.perk`, if you add one, is not fed through the two walks above. The compiler type-checks it against the portable subset, rejects free JavaScript and HTML tags, and emits a widget document and a `State` struct. Its sources are the same resolvers, reached over `__data.json?__client=native`, with a projection of the fields that screen reads. The web page's HTML and payload stay the web template's reads. See [Native screens](/docs/native-screens/).

## Where to read more

- [Blocks and updates](/docs/blocks-and-updates/) for what exactly re-renders, and its limits.
- [State and events](/docs/state-and-events/) for handlers and the `$s` rewrite.
- [JS value semantics](/docs/js-value-semantics/) for how Rust matches the browser's output.
