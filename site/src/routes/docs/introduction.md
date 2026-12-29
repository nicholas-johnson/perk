---
title: Introduction
description: What Perk is, the idea behind it, who it is for, and what you can build in 0.24.
section: Start here
order: 101
---

Perk is a small web framework for writing pages as a template, a script, and a stylesheet in one `.perk` file. At build time the compiler turns each page into a **native Rust render function** plus, only when the page needs one, a **small browser module** for its interactive parts. The server sends complete HTML, so a visitor can read the page before any JavaScript runs.

If you have used Svelte or SvelteKit, the authoring model will feel familiar. What is different is *where each language runs*.

## The core idea: Rust renders, the browser responds

Most component frameworks render the first view of a page by running the same JavaScript components on the server that later run in the browser. That means production needs a JavaScript engine on the server, or the page waits for a bundle before it shows anything useful.

Perk splits the work differently:

| Work | Runs in | Written in |
| --- | --- | --- |
| Routing, sessions, CSRF checks | Rust server | Framework code |
| Loading data from your services | Rust server | Your Rust resolvers |
| The first HTML of every page | Rust server | Your template, compiled to Rust |
| Click handlers and page logic | Browser | Your JavaScript |
| Re-rendering after state changes | Browser | Your template, compiled to JavaScript |

The template is the one thing that runs in both places. The compiler reads it once and emits two renderers from the same tree: Rust for the first response, JavaScript for updates. To make sure both produce the *same text*, template expressions are deliberately limited to a small language that has defined behaviour in both targets (see [Expressions](/docs/expressions/)). Anything that needs real logic, like formatting a date, belongs in a Rust resolver, where you compute it once and expose it as a field.

Event handlers are the opposite. They only ever run in the browser, so they can be any JavaScript you like.

## A taste

Here is a complete page. It is compiled by the real compiler every time this site is built; expand the panels under it to see the generated Rust and JavaScript.

```perk title=greeting.perk
<script>
  import { account } from "$sources";
  let editing = $state(false);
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
```

What happens with this page:

- `account` is a **data source**: a Rust function in your crate that returns a typed view. Because it is loaded with `load="server"`, Rust calls it during the request and writes `Hello, …` straight into the HTML.
- `editing` is **state**. The `{#if editing}` region depends on it, so the compiler makes that region a *block*: Rust renders its initial contents, and the browser module gets a function to re-render it when `editing` changes.
- The form inside the block reads `data.displayName`, and the browser may need to re-render it. So the compiler passes exactly that one field to the browser in a small JSON payload. Nothing else from the view crosses over.
- The `<form method="post">` gets a CSRF token automatically, whether Rust or the browser renders it.

Remove the toggle and render the plain form directly. Rust can then send the whole page without JavaScript.

## Who it is for

Perk is aimed at teams who:

- already run Rust services and want server-rendered pages without adding a Node.js tier,
- care about pages that are readable and usable before JavaScript loads,
- want interactivity in the places that need it, written as ordinary JavaScript, rather than a client-side application for every page,
- like knowing exactly which data reaches the browser.

It is probably not what you want today if you need a large single-page application, a rich component library, or a mature ecosystem. See the [FAQ](/docs/faq/) for more on fit.

## Perk 0.24

[Perk 0.24](/docs/perk-0-24/) lets web pages react to a change of route. Declare the paths your page can display with `page.routes` and read `page.route` in an effect. Perk updates the URL and browser history without requesting another HTML document.

[Perk 0.23](/docs/perk-0-23/) demonstrates the Flux pattern on native screens. [Perk 0.22](/docs/perk-0-22/) introduced native services, effects, `Canvas` and `RichText`. [Perk 0.21](/docs/perk-0-21/) added `Chart` and opt-in pinch and pan on `Image`. [Perk 0.20](/docs/perk-0-20/) added individual keyed row updates on the web, iOS and Android. [Perk 0.19](/docs/perk-0-19/) added offline collections, live activity and typed device actions for iOS and Android.

What works today:

- `.perk` pages with `{expr}`, `{#if}`, `{#each}`, `<DataSource>`, event handlers, `$state`, a per-page stylesheet scoped to the file that wrote it, layouts, `[param]`, `[...rest]` and `[[optional]]` segments, and components imported from `src/lib`.
- [Bindings and derived values](/docs/state-and-events/#derived-values-and-bindings) for inputs and calculations, plus [keyed lists](/docs/blocks-and-updates/#editing-server-records) that keep drafts when rows move.
- Server and client data sources with [targeted refresh](/docs/client-loading/#dependency-keys). [Enhanced forms](/docs/form-actions/#progressive-enhancement) can refresh just the saved data and show validation errors beside the fields.
- Server-side sessions, with a file store that keeps a sign-in across a restart, CSRF-checked form actions, and sensible cache headers.
- Prerendering of public pages to static HTML.
- A `.native.perk` phone screen beside a web page: the same route and the same resolvers, a separate projection, and a session token for the phone. `perk native` builds the screens into an iOS app and an Android app, and every widget in them is a SwiftUI or Jetpack Compose view. A web reader stays a web page. See [Native screens](/docs/native-screens/) and the [phone app tutorial](/tutorials/phone-app/).

See [Pages and routes](/docs/pages-and-routes/) for layouts, path segments and component imports, and [Styling](/docs/styling/) for `data-perk` scoping. What is still open is listed on the [roadmap](/docs/roadmap/).

> [!IMPORTANT]
> Until 1.0, a minor release may change the API. Patch releases in the 0.24 series preserve it.

## Where to go next

- [Getting started](/docs/getting-started/) walks you through creating a crate from scratch and serving your first page.
- [How it works](/docs/how-it-works/) follows one request from `build.rs` to a click in the browser.
- [Your first page](/tutorials/your-first-page/) is a hands-on tutorial if you prefer learning by building.
- [Template syntax](/docs/template-syntax/) is the complete reference for what you can write in a page.
