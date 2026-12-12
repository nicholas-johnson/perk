---
title: FAQ
description: Short answers to common questions about Perk, its design choices, and whether it fits your project.
section: Project
order: 703
---

## Is Perk ready for production?

Not yet, for most teams. Version 0.4 builds on 0.3, the first milestone of a [design proposal](/docs/design/). The code is tested and its security defaults are deliberate, but sessions are kept by a single process unless you use the Redis store, a component's `$state` is shared by every use on the page, and a route can take only one parameter. Use it to evaluate the model, build internal tools, or contribute. The [roadmap](/docs/roadmap/) lists every gap.

## Do I need Node.js or a bundler?

No. The compiler is a Rust build dependency and runs inside `cargo build`. The browser JavaScript it produces is plain ES modules served by your Rust binary. There is no npm step, no `node_modules`, and no JavaScript engine on the server.

## Does the server run my JavaScript?

Never. Your page script and event handlers run only in the browser. The server runs the template, compiled to Rust, and your Rust resolvers. That split is the core idea; see [Introduction](/docs/introduction/).

## Does it use WebAssembly?

No. Rust runs on the server as native code. The browser runs JavaScript. Nothing is compiled to Wasm.

## Why can't I call a function in a template?

Because the template is rendered twice: once by Rust, then again by the browser for any part that changes. Both must produce identical text, and Rust cannot run an arbitrary JavaScript function, nor guarantee the browser's locale, time zone or engine behave the same way. Compute the value in your resolver and expose it as a field. See [Expressions](/docs/expressions/#why-the-language-is-small).

## Why does `{name || "Anonymous"}` show `true`?

In Perk templates, `&&` and `||` produce booleans in both renderers. Use `{#if name}{name}{:else}Anonymous{/if}`. See [Expressions](/docs/expressions/#and-return-booleans).

## How is this different from SvelteKit?

The authoring model is inspired by Svelte: a template, a script and a style in one file, with `$state` and `{#if}`/`{#each}` blocks. The differences are where code runs and how much ships:

| | SvelteKit | Perk 0.4 |
| --- | --- | --- |
| Server rendering | JavaScript on Node or an edge runtime | Native Rust, compiled from the template |
| Data loading | JavaScript `load` functions | Rust resolvers in `crate::sources` |
| Browser code | Hydrates the whole page | Adopts only the blocks that can change |
| Static pages | Ship the framework unless configured otherwise | Ship no JavaScript at all |
| Template expressions | Any JavaScript | A small, portable subset |
| Maturity | Mature ecosystem | First milestone |

## Can one route have a phone screen?

Yes. `account.native.perk` is the phone screen for the same URL as `account.perk`. The web page stays one template compiled to HTML and a browser module. The screen is a separate file, checked against the portable subset, with its own field projection. Android and iOS share that file. This release emits the screen as data; it does not draw it. See [Native screens](/docs/native-screens/).

## How is this different from htmx or Leptos?

Briefly: htmx keeps all rendering on the server and swaps HTML fragments over the network; Perk renders updates in the browser from state, without a round trip. Leptos and similar Rust frameworks compile Rust components to WebAssembly for the browser; Perk keeps Rust on the server and writes the browser half in JavaScript. Pick whichever matches where you want your logic to live.

## Is there hydration?

No. The browser does not re-render the page on load. It finds the `<!--perk:…-->` markers around the blocks Rust rendered, attaches delegated event listeners, and leaves the DOM alone until state changes. See [Blocks and updates](/docs/blocks-and-updates/#markers).

## How much JavaScript does a page ship?

A page with no state, handlers or page script ships none: not even a `<script>` tag. An interactive page loads its own module (the account demo's is 685 bytes gzipped) plus the shared runtime (about 3.2 KB gzipped, cached across pages).

## What does the browser learn about my data?

Only what browser code reads. If a block or handler the browser runs reads `data.displayName`, the payload contains `{"displayName": …}` for that source and nothing else. Fields the page renders only on the server stay out of the payload. The page's `__data.json` returns the fields any of its templates read, which the HTML shows anyway, and a field no template reads is never serialized. A phone screen has its own projection, selected with `__client=native`. That split keeps the phone's fields out of the HTML. It does not hide them from a caller who asks for that shape. See [The handoff payload](/docs/handoff-payload/) and [Native screens](/docs/native-screens/#one-resolver-one-projection-per-view).

## Can I use TypeScript?

Not in this release. Page scripts and handlers are copied into the browser module as written, without a compile step, so they must be JavaScript the browser understands.

## Can I import npm packages or other modules in a page script?

No. `import { … } from "$sources"` names a data source, and `import Name from "$lib/….perk"` inlines a [component](/docs/pages-and-routes/#components). Other imports are not resolved or bundled.

## Why are arrays not allowed in `$state`?

The server renders the page with each state variable's initial value, so that value must mean the same thing in Rust and JavaScript. Primitive literals do. Arrays and objects need more design (and keyed list updates to be pleasant), which is on the [roadmap](/docs/roadmap/).

## Do my view fields need camelCase?

No. Templates read JSON-style names like `data.displayName`. The Rust renderer converts each name to snake case to read the field, and the data sent to the browser is built under the template's names, so `display_name` works as written. `#[serde(rename_all = "camelCase")]` is optional. See [Field names](/docs/data-sources/#field-names).

## Can a page read the URL or query string?

A route can take one parameter. `blog/[slug].perk` is `/blog/{slug}` and `{slug}` is in the template. See [Pages and routes](/docs/pages-and-routes/#one-dynamic-segment). Sources can read both the parameter and the query string, through an args struct; see [Arguments](/docs/data-sources/#arguments). A template cannot read the query string directly, so a value like `?next=` must come through a source's view. Rest parameters, optional segments and a second dynamic segment are on the [roadmap](/docs/roadmap/).

## Why did I lose focus while typing?

The input is inside a block that re-renders on every keystroke, usually because its `value` reads the state its own handler sets. Leave the input uncontrolled. See [Blocks and updates](/docs/blocks-and-updates/#granularity-and-its-costs).

## Can I add my own axum routes or middleware?

Yes. `App::into_router()` returns a normal `axum::Router`. Merge it with your own routes, nest it, or wrap it in `tower` layers before passing it to `axum::serve`.

## Does Perk have authentication?

Yes. A server-side session sits behind the `perk_session` cookie. You verify the visitor, then call `ctx.login(id)`. `ctx.require_user()` rejects an anonymous request. The login path, the `Secure` flag, the store (memory, file, or Redis), and the idle timeout are set in `perk.toml`. The cookie name, domain, and lifetime stay fixed. See [Authentication](/docs/security/#authentication).

## Where do sessions live?

On the server, behind the `perk_session` cookie. The default idle timeout is 12 hours. `App::new` keeps the map in memory, so a restart of that process signs everyone out. A file store keeps the sign-in for one process, and the Redis store shares it across processes. Set either in `perk.toml`, or with `App::session_store`. See [Sessions](/docs/sessions/).

## Is there a CLI?

No framework CLI exists. `cargo build`, `cargo run` and `cargo test` are all you need. The `serve` and `build` commands in the demo are implemented in its own `main.rs`. See [CLI](/docs/cli/).

## How do I report a bug or contribute?

Read [Contributing](/docs/contributing/). Small, focused changes with a test are the easiest to review.
