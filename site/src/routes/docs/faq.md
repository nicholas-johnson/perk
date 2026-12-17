---
title: FAQ
description: Short answers to common questions about Perk, its design choices, and whether it fits your project.
section: Project
order: 703
---

## Is Perk ready for production?

Version 0.8 is the current release. The code is tested and its security defaults are deliberate. Sessions stay in one process unless you use the Redis store. Use it to evaluate the model, build internal tools, or contribute. The [roadmap](/docs/roadmap/) lists what is still open.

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

| | SvelteKit | Perk 0.8 |
| --- | --- | --- |
| Server rendering | JavaScript on Node or an edge runtime | Native Rust, compiled from the template |
| Data loading | JavaScript `load` functions | Rust resolvers in `crate::sources` |
| Browser code | Hydrates the whole page | Adopts only the blocks that can change |
| Static pages | Ship the framework unless configured otherwise | Ship no JavaScript at all |
| Template expressions | Any JavaScript | A small, portable subset |
| Maturity | Mature ecosystem | First milestone |

## Can one route have a phone screen?

Yes. `account.native.perk` is the phone screen for the same URL as `account.perk`. The web page stays one template compiled to HTML and a browser module. The screen is a separate file, checked against the portable subset, with its own field projection. Android and iOS share that file. `perk native` builds the screens into an iOS app and an Android app, and every widget in them is a SwiftUI or Jetpack Compose view. The native app owns navigation and lifecycle. Use the optional [WebView](/docs/native-screens/#embedded-documents) to host an individual document. See [Native screens](/docs/native-screens/) and the [phone app tutorial](/tutorials/phone-app/).

## How is this different from htmx or Leptos?

Briefly: htmx keeps all rendering on the server and swaps HTML fragments over the network; Perk renders updates in the browser from state, without a round trip. Leptos and similar Rust frameworks compile Rust components to WebAssembly for the browser; Perk keeps Rust on the server and writes the browser half in JavaScript. Pick whichever matches where you want your logic to live.

## Is there hydration?

No. The browser does not re-render the page on load. It finds the `<!--perk:…-->` markers around the blocks Rust rendered, attaches delegated event listeners, and leaves the DOM alone until state changes. See [Blocks and updates](/docs/blocks-and-updates/#markers).

## How much JavaScript does a page ship?

The demo article and plain login form ship zero JavaScript. On a cold visit the test counter loads 6,884 B and the demo account loads 12,773 B before compression. Routes share hashed modules for the features they use.

## What does the browser learn about my data?

Only what browser code reads. If a block or handler the browser runs reads `data.displayName`, the payload contains `{"displayName": …}` for that source and nothing else. Fields the page renders only on the server stay out of the payload. The page's `__data.json` returns the fields any of its templates read, which the HTML shows anyway, and a field no template reads is never serialized. A phone screen has its own projection, selected with `__client=native`. That split keeps the phone's fields out of the HTML. It does not hide them from a caller who asks for that shape. See [The handoff payload](/docs/handoff-payload/) and [Native screens](/docs/native-screens/#one-resolver-one-projection-per-view).

## Can I use TypeScript?

Yes. Use `<script lang="ts">` in a page or component. Perk erases annotations at build time in Rust. The browser runs the resulting JavaScript.

```perk title=counter.perk
<script lang="ts">
  type Count = number;
  let count: Count = $state(0);
  function add(step: Count): void {
    count += step;
  }
</script>

<button onclick={() => add(1)}>{count}</button>
```

Perk supports type aliases, interfaces, generic arguments, assertions and separate `import type` declarations. Write plain JavaScript inside event attributes. Move declarations that need runtime code, such as enums, into an imported `.ts` file bundled with `esbuild`. Perk checks syntax and erases types. Use a TypeScript checker for external modules and [`perk types`](/docs/cli/#perk-types) for generated route and data declarations.

## Can I import npm packages or other modules in a page script?

`import { … } from "$sources"` names a data source, and `import Name from "$lib/….perk"` inlines a [component](/docs/pages-and-routes/#components). A package import or a `.ts` file in the page script is bundled for the browser with `esbuild`, when that program is on `PATH`. The server does not run it.

## What can `$state` hold?

A literal string, number, boolean, `null`, array or object. Arrays and objects may nest. Web pages can also initialise state from an imported server field such as `$state(records.items)`. A name or an expression such as `1 + 2` is rejected, because the server renders the initial value.

## Do my view fields need camelCase?

No. Templates read JSON-style names like `data.displayName`. The Rust renderer converts each name to snake case to read the field, and the data sent to the browser is built under the template's names, so `display_name` works as written. `#[serde(rename_all = "camelCase")]` is optional. See [Field names](/docs/data-sources/#field-names).

## Can a page read the URL or query string?

A route can take several `[param]` segments, a rest segment (`[...path]`) and optional segments (`[[slug]]`). `{slug}` is in the template. See [Pages and routes](/docs/pages-and-routes/). Sources can read the parameters and the query string through an args struct. A template cannot read the query string directly.

## Why did I lose focus while typing?

Check that each editable row has a unique, stable key. Changing the key, removing a branch or changing the element type can create a new input. Use `bind:value` on the existing input. See [Blocks and updates](/docs/blocks-and-updates/#editing-server-records).

## Can I add my own axum routes or middleware?

Yes. `App::into_router()` returns a normal `axum::Router`. Merge it with your own routes, nest it, or wrap it in `tower` layers before passing it to `axum::serve`.

## Does Perk have authentication?

Yes. A server-side session sits behind an opaque cookie. You verify the visitor, then call `ctx.login(id)`. `ctx.require_user()` rejects an anonymous request. The login path, the `Secure` flag, the store, the idle timeout, the cookie name, the domain and the lifetime are set in `perk.toml`. See [Authentication](/docs/security/#authentication).

## Where do sessions live?

On the server, behind the `perk_session` cookie. The default idle timeout is 12 hours. `App::new` keeps the map in memory, so a restart of that process signs everyone out. A file store keeps the sign-in for one process, and the Redis store shares it across processes. Set either in `perk.toml`, or with `App::session_store`. See [Sessions](/docs/sessions/).

## Is there a CLI?

No framework CLI exists. `cargo build`, `cargo run` and `cargo test` are all you need. The `serve` and `build` commands in the demo are implemented in its own `main.rs`. See [CLI](/docs/cli/).

## How do I report a bug or contribute?

Read [Contributing](/docs/contributing/). Small, focused changes with a test are the easiest to review.
