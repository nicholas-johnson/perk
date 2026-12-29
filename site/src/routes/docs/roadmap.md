---
title: Roadmap
description: Perk 0.24, reactive routes, implementation milestones and current limits.
section: Project
order: 702
---

**Perk 0.24 adds reactive routes for web pages.** See the [worked example and upgrade guide](/docs/perk-0-24/), [current capabilities](#what-exists-today) and [known limits](#known-limits-in-what-exists).

**Perk 0.7 completed P0 through P3.** Try [derived values and bindings](/docs/state-and-events/#derived-values-and-bindings), [editable keyed lists](/docs/blocks-and-updates/#editing-server-records) and [progressive forms](/tutorials/profile-form/). The [JavaScript budget](/docs/performance/#javascript-per-route) shows what each route sends.

The [implementation roadmap on GitHub](https://github.com/nicholas-johnson/perk/tree/main/roadmap) breaks each milestone into tasks and acceptance checks.

## What runs where

| Target | Contract |
| --- | --- |
| Server | Compile every initial web render to Rust. Resolvers, actions and request handling stay in Rust. No Node process, embedded JavaScript engine or runtime evaluation of application scripts. |
| Browser | Send HTML and CSS first. Generate JavaScript for the interactions the route uses. Ordinary links and POST forms keep working with scripts disabled. |
| iOS and Android | Keep separate `.native.perk` views backed by SwiftUI and Jetpack Compose. Share routes, data contracts and supported expression semantics. The native app owns navigation, screen composition and lifecycle. Its core runs without a browser or JavaScript engine. |

**Native by design.** Perk aims to support the full range of platform capabilities, including native SDKs, custom views and embedded web content. An opt-in WebView can occupy a region or a full screen while native code controls navigation and lifecycle. See [Native screens](/docs/native-screens/) for current support.

**Syntax parity has a boundary.** A browser handler can call arbitrary JavaScript. An expression that affects the first HTML must compile to Rust. A shared expression on a phone must also have a native implementation. Reject unsupported expressions at build time and suggest a resolver field or a browser handler. Never silently defer missing HTML to the browser.

## Priorities

### P0. Keep the runtime small and make the compiler scope-aware

**Complete.** The test counter now loads 6,836 B of JavaScript, down from 14,600 B. Navigation and client loading have separate hashed modules. The article and plain login form still ship zero JS. CI starts the compiled example servers without Node on the tool path and measures both JavaScript and inline data.

Oxc resolves JavaScript references at build time. Function parameters and local variables can shadow state names. See [state and events](/docs/state-and-events/) and [performance](/docs/performance/#javascript-per-route) for examples.

### P1. Support everyday Svelte syntax

**Complete.** Templates now support arithmetic, ternaries, optional field access, nullish fallback, `class:`, empty-list branches and local `{@const}` declarations. The compiler tracks pure `$derived` expressions and lowers simple input bindings.

```perk title=quantity.perk
<script lang="ts">
  let quantity: number | undefined = $state(1);
  let discount = $state(false);
  let price = $derived(discount ? 10 : 12);
  let total = $derived((quantity ?? 0) * price);
</script>

<label>Quantity <input type="number" min="0" bind:value={quantity} /></label>
<label>Discount <input type="checkbox" bind:checked={discount} /></label>
<p class="total" class:large={quantity >= 10}>Total £{total}</p>
```

Clearing the number field sets it to `undefined`. Here `?? 0` keeps the total at zero. See [state and events](/docs/state-and-events/#derived-values-and-bindings) and [TypeScript declarations](/docs/cli/#perk-types).

Native screens use the same operators and support `<TextField bind:value={draft} />`. Server-only arithmetic on a receipt ships no JavaScript or JSON handoff.

### P2. Preserve the user's work during updates

**Complete.** [Editable lists](/docs/blocks-and-updates/#editing-server-records) move existing keyed rows and preserve draft fields across refreshes. The browser patches text, attributes and control properties. Chromium tests cover input identity, selection, focus and cleanup after removal.

[Browser hooks](/docs/state-and-events/) include `$effect`, `onMount`, `onDestroy`, `tick()`, element actions and `bind:this`. Use `{#key}` to reset a subtree. [Components](/docs/pages-and-routes/#components) support typed prop declarations, callback props, spreads with known fields and local parameterised snippets.

### P3. Make forms and data refresh progressive

**Complete.** [Enhanced POST forms](/docs/form-actions/#progressive-enhancement) share the Rust action and validation with ordinary forms. The browser handles pending state, cancellation, field feedback and uncertain completion. Native apps keep their existing action protocol.

[Dependency keys](/docs/client-loading/#dependency-keys) target page-local refreshes. Custom pending, empty and failure templates accept static HTML. The profile example verifies that two saves refresh only the account and that a delayed response cannot overwrite the latest view. P7 adds browser promises and P10 adds layout caching in Perk 0.9.

### P4. Improve routing and opt-in navigation

**Complete in Perk 0.8.** [Route groups and layout resets](/docs/pages-and-routes/#route-groups-and-layout-resets), parameter matchers, nested error pages and trailing slash settings work in the Rust compiler and router. The prerender crawler, Swift and Kotlin share the same route precedence.

[Opt-in navigation](/docs/pages-and-routes/#client-navigation) updates layouts, head and styles, handles history and focus, and announces the destination. The navigation demo tests guards, preloading, repeat visits and stale responses in Chromium. Perk also supports [persistent layouts, snapshots and shallow routing](/docs/pages-and-routes/#persistent-layouts-and-history).

### P5. Add advanced capabilities on demand

**Implemented in Perk 0.8.** The [P5 measurements](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p5-advanced-features.md) cover a real reverse proxy, request counts and browser module sizes.

| Capability | Supported scope |
| --- | --- |
| [Ordered HTML streaming](/docs/server-loading/#ordered-html-streaming) | Optional late sections in one Rust response, with a static failure message and zero extra JS. |
| [Portable helpers](/docs/expressions/#portable-helpers) | Two-argument `Math.min` and `Math.max` and scalar membership in local lists. |
| [Component state](/docs/pages-and-routes/#sharing-component-state) | Explicit bindings, page and layout context, two imported component alternatives and CSS entrances. |
| [Remote operations](/docs/data-sources/#typed-remote-operations) | Generated Rust and TypeScript contracts, batched queries and separate commands with application-controlled rollback. |

Perk 0.9 introduced experimental parallel streaming. Perk 0.10 stabilised it for [independent sections](/docs/server-loading/#parallel-streaming). Arbitrary server-side JavaScript and runtime component lookup remain outside the supported syntax.

### P6. Developer tools

**Released in Perk 0.9.** The [CLI guide](/docs/cli/#perk-lsp) covers language server setup, structured diagnostics, accessibility warnings, improved resolver types and the blog and dashboard starters.

### P7. Syntax and reactivity

**Released in Perk 0.9.** Reactive blocks inside server-rendered loops use each row’s scope. Conditional spreads and component choices require known keys and imports. Exit transitions respect reduced motion. Browser promise blocks render their pending branch on the server. Logical operators preserve the selected value across targets.

### P8. Assets and rendering performance

**Released in Perk 0.9.** Imported files have content-based URLs. Responsive images use native browser selection with AVIF, WebP and a fallback. The initial experimental version of `load="parallel"` sent each completed section as HTML. Scripts place results in their slots. With scripts disabled, results appear below the shell in completion order.

### P9. Native extensibility

**Released in Perk 0.9.** App-provided SwiftUI and Compose views have typed properties and events. Adaptive rows respond to width and text size. An example integrates a location SDK. Each application controls permissions and platform lifecycle.

### P10. Application architecture

**Released in Perk 0.9.** Opt-in navigation supports persistent layouts, shallow history and snapshots. Structured resolver arguments and fixed-path Rust endpoints extend the server API. Optional service workers cache only versioned assets and notify the browser when an update is waiting.

## Deliberate differences from SvelteKit

Keep arbitrary JavaScript loaders, npm execution during SSR, browser-only application shells and adapters requiring a JavaScript server outside the core roadmap. Use Rust sources for shared data and generate typed client access. Preserve the restriction on raw HTML from client state. A feature that requires a DOM belongs in the browser. A phone screen uses a native control or action for the same task.

## What exists today

| Area | Available in 0.24 |
| --- | --- |
| Pages | `.perk` files under `src/routes`, file-path routing, `index.perk`, nested directories, `layout.perk`, several `[param]` segments, a rest segment (`[...path]`, one or more segments, must be last), and optional segments (`[[slug]]`, a missing name is `""`). A `.md` file is a page too: front matter and rendered Markdown in the layout's slot, with `page` and `pages` for that directory. A `.native.perk` file is the phone screen for the same path |
| Components | `import Name from "$lib/….perk"` (or a relative `.perk` path), inlined into the page or layout, with required props, one default `<slot />`, and named slots (`<slot name="title" />`, filled by `slot="title"`). The first use on a page keeps its `$state` names; later uses on that page get their own. A top-level `let name = "…"` is a default prop. An event on the tag lands on the root element unless consumed as a callback prop. Typed `$props()`, prop aliases, rest forwarding, known-field spreads and local snippets are supported. A prop passed as a path can be read by field (`user={data.author}`, then `{user.name}`) |
| Template | Text, `{expr}`, static/bound/mixed attributes, `{#if}`/`{:else if}`/`{:else}`, `{#each list as item, i}`, a keyed `{#each list as item (key)}`, comments. Use `{:else}` for empty lists, `{@const}` for local values and `class:` for conditional classes. Keyed rows move in place. `{#key}` resets a subtree |
| Expressions | Field reads, `.length`, arithmetic, ternaries, `?.`, `??`, literals, `!`, `&&`, `\|\|`, `===`, `!==`, `<`, `<=`, `>`, `>=`, evaluated with JavaScript semantics in Rust |
| Interactivity | `$state` literals and imported server fields on web pages. Pure `$derived` expressions, input bindings, lifecycle hooks and element actions. `on<event>` handlers with any JavaScript, page script code, delegated events. `export const navigate = true` swaps `[data-perk-outlet]` or `main`. Bare imports and `.ts` / `.tsx` files bundle with esbuild when that program is on `PATH`. The server does not run the bundle |
| Updates | Perk updates eligible text and attributes directly and reconciles structural changes. `reload("source")` refreshes projected state and preserves edited fields on matching rows |
| Data | `<DataSource>` with `load="server"` (concurrent, once per request), [`load="stream"`](/docs/server-loading/#ordered-html-streaming) (document order), [`load="parallel"`](/docs/server-loading/#parallel-streaming) (completion order) and `load="client"` (cached per page with Retry, custom loading states and targeted refresh via `depends` and `reload`) |
| Handoff | A minimal, HTML-safe JSON payload with only the fields browser code reads |
| Server | `App` on axum, form actions, `Redirect`, typed `Error` responses, `Server-Timing`. `App::host_name` and `perk::by_host` dispatch by host. Multipart bodies, 8 MiB unless `[server] upload_limit` says otherwise. `Outcome::Invalid` re-renders the posting page with feedback and values. `use:enhance` negotiates JSON and optional targeted refresh. A `Perk-Client: native` post of an invalid form gets JSON. `App::websocket` and `App::command` exist. A socket sees sign-out when its handler is reading through `LiveSocket::recv` |
| Security | Server-side sessions with opaque cookies, session rotation at sign-in, file and Redis stores, automatic CSRF tokens, origin checks, cache headers for personalised pages. `[sessions]` sets the cookie name, domain, lifetime, and extra named cookies. A string bag (`ctx.insert` / `ctx.get`). `ctx.logout_user` deletes every session for that user. A `Perk-Client: native` post receives the same session id as a bearer token |
| Phone | A `.native.perk` screen is drawn by a real app on iOS and on Android. `perk native run ios` and `perk native run android` build a debug app, open it in a simulator or an emulator, and redraw it when a screen is saved. `perk native build` makes the signed `.ipa` and `.aab` the stores take. Every widget is a SwiftUI or Jetpack Compose view, with navigation, data sources, actions, a session token in the Keychain or the Keystore, and `[native] min_version` to turn old apps away. One set of test vectors holds the two runtimes to the same behaviour |
| Static output | `prerender = true` on a page or layout, dynamic routes with `App::entries`, a link-checking crawl, `[build] output = "static"`, `[build] base` for a subdirectory or relative URLs, `App::build(dir)`, `perk new --static` |
| Document head | `<head>` blocks and `<title>` anywhere, keyed and merged innermost-first, title templates, `<html />` and `<body />` attributes |
| Files | Hashed imports, responsive images, optional service worker, `public/`, file routes (`App::file`, `App::prerendered_file`), `404.perk` |
| Styling | One hashed stylesheet per page, scoped to the file that wrote it. `:global` and `perk.toml` `[build] css_scope = false` opt out |
| Developer tools | [Template checks](/docs/cli/#perk-check) with optional TypeScript, accessibility warnings, [prop rename and references](/docs/cli/#perk-lsp), projected types, browser tests and coverage |

## Perk 0.24 and beyond

Perk 0.24 adds [reactive routes](/docs/pages-and-routes/#reactive-routes). [Perk 0.23](/docs/perk-0-23/) shows how to replay service events without a device. [Perk 0.22](/docs/perk-0-22/) added native services, ordered commands and effects. Perk 0.21 added opt-in pinch and pan on native `Image`. Perk 0.20 added indexed updates for keyed lists. Perk 0.19 added revision-checked editing, shared local collections, offline attachments, maps and device sessions. Perk 0.18 added offline collections, ordered activity, typed actions and device integrations. Perk 0.17 added native component state, independent and dependent reads, expression timers and offline replay. Perk 0.16 added shared native controls, profile checks and streaming uploads. Perk 0.15 added optional module bundling and incremental asset builds. Perk 0.14 added Mac build diagnostics, HTTP service tests and upgrade checks. Perk 0.13 added a seek slider, programmatic seeking and playback events to native Audio. Perk 0.12 added keyboard navigation and locally signed macOS builds (P17c and P17d) and conditional browser modules (P22). Perk 0.11 introduced offline text, purchases, responsive layouts, the macOS preview, typed request state, route guards and persistent layout subscriptions. Physical device, tablet and store checks remain open. P17.1 adds automated production checks. Manual screen reader checks remain open. P18 defines the [compatibility policy](/docs/compatibility/) and tests upgrades and rollback. P23 and P23.1 ship [optional browser module processing](/docs/styling/#browser-module-assets) in 0.15.

| Priority | Milestone | Work |
| --- | --- | --- |
| [P11](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p11-performance.md) | Rendering performance | Generate direct text and attribute updates and stabilise parallel streaming. |
| [P12](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p12-developer-experience.md) | Developer experience | Check TypeScript in templates, infer more Rust types and support rename and refactoring. |
| [P13](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p13-svelte-syntax.md) | Svelte syntax parity | Expand spreads, props, transitions and portable expressions. |
| [P14](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p14-mobile-components.md) | Mobile components | Free native widget names for web imports and expand the shared iOS and Android controls. |
| [P15](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p15-native-maturity.md) | Native maturity | Test physical devices and integrate camera capture, offline downloads and purchases. |
| [P16](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p16-responsive-layouts.md) | Responsive native layouts | Adapt grids, styles and list-detail navigation to the window on phones and tablets. |
| [P17](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p17-native-desktop.md) | Native desktop apps | Build and test SwiftUI apps for macOS. Windows is a follow-up. |
| [P17.1](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p17-1-production-readiness.md) | Production readiness | Run security, accessibility and proxy tests against a local HTTP service. |
| [P18](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p18-stability.md) | 1.0 stability | Check the documented interfaces, packaged applications and server rollback before release. |
| [P19](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p19-request-scoped-state.md) | Typed request-scoped state | Share typed Axum extensions across request handlers and track personalised reads for caching. |
| [P20](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p20-route-guards.md) | Route guards and route-level middleware | Apply nested guards before loading protected page or layout data for HTML and data requests. |
| [P21](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p21-persistent-layout-lifecycle.md) | Persistent layout lifecycle | Keep layout effects alive across compatible visits and dispose of them on removal or identity change. |
| [P22](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p22-browser-module-lifecycle.md) | Browser module lifecycle | Mount browser modules on demand and clean up across navigation and document restoration. |
| [P23](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p23-asset-processing.md) | Optional asset processing | Discover browser modules and integrate external build tools with rebuilds and fingerprinted assets. |
| [P23.1](/docs/styling/#incremental-builds) | Incremental asset builds | Reuse unchanged bundles, batch esbuild entries and skip redundant Tailwind runs. |

## Native composition in Perk 0.17

P33–P37 cover [scoped component state, dependent reads and dynamic polling](/docs/native-screens/#independent-and-dependent-reads). [Inspection and replay](/docs/cli/#inspect-and-replay-native-screens) show how an interaction changes the screen and which fields reach it.

## Native screens in Perk 0.16

Perk 0.16 includes P24–P32 for iOS and Android. See [native screens](/docs/native-screens/#profiles-commands-and-refresh) for syntax and the [credit demo](https://github.com/nicholas-johnson/perk/tree/main/examples/native-controls) for device checks.

| Priority | Milestone | Work |
| --- | --- | --- |
| [P24](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p24-native-support-files.md) | Native support files | Keep a shared helper in both builds after removing the view that used to supply it. |
| [P25](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p25-native-themes.md) | Named themes and typography | Switch colours, fonts and type sizes for built-in widgets and custom controls together. |
| [P26](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p26-native-identity.md) | Native requests and private state | Switch profiles under one token, reject stale replies and verify the expected profile on the server. |
| [P27](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p27-native-action-results.md) | Structured native action results | Post JSON, handle field errors and conflicts, and check a receipt after a lost response. |
| [P28](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p28-native-data-refresh.md) | Native data refresh and privacy | Refresh by name, invalidate after writes, hide stale values and pause polling off screen. |
| [P29](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p29-native-forms.md) | Native forms from server data | Keep edits through refreshes, focus invalid fields and update related values together. |
| [P30](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p30-native-view-values.md) | Records and lists in `NativeView` | Generate Swift and Kotlin types for structured properties and events. |
| [P31](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p31-native-site-navigation.md) | Cross-site navigation | Open a route on an allowed site after checking unsaved edits and preserve the saved home. |
| [P32](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p32-native-uploads.md) | Streaming native uploads | Upload large files with bounded memory, progress and cancellation. |

## Not built yet

These are the remaining gaps and limits of the current implementation.

### Phone apps

Perk 0.8 supports [native screens](/docs/native-screens/), optional embedded documents, persistent preferences, paginated search, multipart uploads, tabs, verified links and optional push registration. The [phone app tutorial](/tutorials/phone-app/) introduces the core workflow. Remaining work includes the following items.

- **Mobile components.** P14 lets web components use names such as `Button` and `Screen`. The [native catalogue](/docs/native-screens/#mobile-controls) adds 37 widgets and examples of specialised views. Device accessibility and lifecycle checks remain open.
- **Platform integrations.** P15 adds [offline text and purchases](/docs/native-screens/#offline-text-and-purchases) and improves camera capture. Physical devices and store sandboxes remain on the acceptance list.
- **Tablet support.** P16 adds [responsive layouts](/docs/native-screens/#responsive-layouts) with window-aware expressions, adaptive grids and split views. Tablet acceptance remains open.
- **Offline content.** Retryable preference writes can wait for connectivity. Downloading private documents and managing their expiry need application-specific access rules.
- **Screens over the air.** Screens ship inside the app, so a changed screen is a new release.
- **Store upload.** `perk native build` stops at the signed file. Uploading it is by hand.

### Authoring

- **Directives.** [Explicit component bindings](/docs/pages-and-routes/#sharing-component-state) work in 0.8. P13 adds [changing attribute sets](/docs/template-syntax/#local-snippets-and-spreads), prop aliases, rest forwarding and transition options. Dynamic attribute names are limited to safe presentation keys.
- **Browser promises.** P7 supports `{#await}` with a pending server fallback. `{@html}` remains restricted to trusted server data.

### State and updates

- **Rendering cost.** P11 updates eligible text and attributes directly. Structural changes still use block HTML and reconciliation.

### Routing and data

- **Structured arguments.** P10 adds nested filters and lists to web sources. The transport still uses query strings, so large inputs belong in commands.
- **TypeScript inference.** P12 follows resolver fields through local modules, imports and aliases. Full Rust type resolution and inference through arbitrary serializers remain open.

A route can take several `[param]` segments, a rest segment (`[...path]`, one or more segments, must be last), and optional segments (`[[slug]]`, a missing name is `""`). A page can call `reload("source")`, and `App::command` accepts a JSON body.

### Server and operations

The account demo supports a loopback HTTP service. See the [production checks and measurements](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p17-1-production-readiness.md) for the proxy test and outstanding manual checks.

### Tooling

- P12 adds [template checks](/docs/cli/#perk-check), references, rename and attribute shorthand expansion. Custom TypeScript configurations and plugins remain outside the checker.

## Known limits in what exists

These work, with constraints worth knowing:

- **State declarations are top-level.** Perk accepts literals and, on web pages, field paths on imported server sources. Oxc checks JavaScript syntax and scopes, while Perk checks the narrower expression language used in templates.
- **The first use of a component keeps its `$state` names.** Further uses on the page get their own. A `let name = "…"` is a default prop, and an event on the tag lands on the root element. See [Components](/docs/pages-and-routes/#components).
- **The module script is read, not run.** The compiler reads literal `prerender` and `navigate` exports, plus `trailingSlash` in Perk 0.8.
- **One `<style>` per page.** A second one silently replaces the first.

## How this list changes

The proposal describes later milestones in prose; the items above are the gaps between it and the code today. If you want to help close one, read [Contributing](/docs/contributing/). If something you need is missing from both lists, the [FAQ](/docs/faq/) covers the most common questions about fit.
