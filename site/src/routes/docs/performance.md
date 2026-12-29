---
title: Performance
description: What Perk does for performance by design, how to measure your own pages, and how the server and browser benchmarks work.
section: Guides
order: 502
---

Perk makes a few structural choices that should keep pages fast: HTML that reads correctly without JavaScript, no JavaScript at all on pages that do not need it, server data loaded concurrently and once, and a native render function instead of a JavaScript engine on the server. This guide explains those choices, shows how to measure your own pages, and is plain about what has and has not been measured.

## Honest status

The [route report](#javascript-per-route) measures the generated JavaScript for a cold visit. Response times and embedded data depend on the request.

The [interactive catalog benchmark](/benchmark/) compares Perk, SvelteKit and Next.js on an Apple M1 Pro with 32 connections. Each request generates 100 products with three tags apiece. The [earlier nine-server comparison](/benchmark/#archive) used a simpler catalog on a Linux Xeon with one pinned core. The change in hardware and workload makes these runs unsuitable for measuring speedups between Perk versions.

### Browser timings

On 17 December 2026, Chrome 159 spent 6 ms on 2,000 direct text and attribute updates and 30 ms on the same changes with HTML reconciliation. Both paths preserved the edited input, focus and selection. The [update benchmark](https://github.com/nicholas-johnson/perk/blob/main/examples/test-pages/tests/patch-benchmark.cjs) reports medians over five runs after 100 warm-up changes. Task time includes profiling overhead.

In the [streaming demo](https://github.com/nicholas-johnson/perk/blob/main/examples/streaming/tests/benchmark.cjs), the first content painted at 64 ms with ordered streaming and 536 ms with a buffered response. With parallel streaming, the fast section appeared at 90 ms and the list at 509 ms. These are medians of three visits through local Apache on the same Mac. The demo deliberately delays the list by half a second.

## What the compiler does for you

### No JavaScript unless the page needs it

A page can calculate totals in Rust and still ship zero JavaScript. State updates, event handlers, browser scripts, client loading, enhanced forms and opt-in navigation add code to routes that use them. The demo's article, home and sign-in pages ship HTML and CSS only. The sign-in page posts a form, and forms work without JavaScript.

### Server sources load concurrently, once

All `load="server"` sources on a page start together in one `try_join!`:

```rust partial
let (src_account, src_plan,) = ::perk::__private::try_join!(
    crate::sources::account(ctx), crate::sources::plan(ctx))?;
```

The time spent waiting is roughly the slowest source, not the sum. Each source is called once per request however many times the template reads it. The demo's acceptance tests assert exactly one upstream read per account page view. If a source fails, the others are dropped and the page returns the error.

Results are not cached between requests, and two different sources that call the same upstream endpoint will call it twice. Share work in your resolvers or your service client if that matters. See [Server loading](/docs/server-loading/).

### Literal coalescing

The Rust render function writes static markup with `out.push_str`. The compiler merges runs of adjacent literal writes into one call, so a stretch of static HTML is a single copy into the output buffer, which starts with 4 KB of capacity. The browser module's render functions get the same treatment for `h += "…"`. You can see the merged writes in [Generated code](/docs/generated-code/).

### Only the fields the browser reads

When the browser has to re-render a server-loaded region, the [handoff payload](/docs/handoff-payload/) carries only the fields that region reads. The account page sends `{"displayName": "…"}`, not the whole account. Reading a whole object, such as passing `data` to a handler, sends the whole view, so read specific fields where you can.

### Prerendering and caching

Routes marked `export const prerender = true` render once when the router starts and are served from memory with `Cache-Control: public, max-age=300`. Assets have content-hashed names and are served with `public, max-age=31536000, immutable`, so a returning visitor downloads a module again only when it changes. See [Prerendering](/docs/prerendering/) and [Caching](/docs/caching/).

## Measuring server time

Every request-time page response carries a `Server-Timing` header:

```text
server-timing: sources;dur=27.167, render;dur=0.032
```

| Metric | Measures |
|---|---|
| `sources` | Wall time from the start of `render` until every server source has resolved. This is mostly upstream latency. |
| `render` | Time from then until the page is built: writing HTML, serialising the payload, and wrapping the document. This is the CPU cost of the template. |

Both are in milliseconds with three decimals. They do not include session lookup, header building, or network time. Prerendered pages and actions do not send the header. A page's `__data.json` does.

Browser developer tools show `Server-Timing` in the timing panel of a request. From the command line:

```bash
curl -s -o /dev/null -D - -H "Cookie: perk_session=…" http://127.0.0.1:3000/account | grep -i server-timing
```

The header above is real: three consecutive requests to the demo's account page, debug build, on one development machine, returned `sources` of 30.2, 27.2 and 27.0 ms and `render` of 0.228, 0.032 and 0.033 ms. The demo adds an imitated 25 ms upstream round trip, which accounts for nearly all of the `sources` time. These are single observations, not a benchmark. Measure release builds for anything you report.

### Reading the two numbers

- **`sources` is high.** The upstream is slow, or a resolver awaits calls one after another. Split independent upstream calls into separate sources so they run concurrently, or `join` them inside the resolver. Consider loading slow, non-essential data with `load="client"` so it stops blocking the first response.
- **`render` is high.** Look for large `{#each}` lists or a big payload. A whole-object read in a browser-rendered region serialises the entire view.
- **Both are low but the page is slow.** The time is elsewhere: the network, a proxy, TLS, or the browser.

## JavaScript per route

The [browser budget check](https://github.com/nicholas-johnson/perk/blob/main/.github/scripts/browser-budget.py) measures a cold visit to each example. It counts each JavaScript URL once, estimates gzip per file and measures the inline JSON separately. In Perk 0.24 the [reactive mail example](/docs/perk-0-24/#try-it-in-the-browser) loads 21,114 B of JavaScript on the first visit (9,006 B gzipped). Switching messages in this example makes no network requests. In an app that loads message data in an effect, measure those requests separately.

The following figures were measured on 17 December 2026 using the development checkout after 0.9.0 with development tools disabled.

| Example | JavaScript | Gzip estimate | Inline JSON |
| --- | ---: | ---: | ---: |
| Article, login or receipt | 0 B | 0 B | 0 B |
| [Streamed activity](/docs/server-loading/#ordered-html-streaming) | 0 B | 0 B | 0 B |
| Client-loaded activity | 8,407 B | 4,090 B | 0 B |
| [Navigation demo](/docs/pages-and-routes/#client-navigation) at `/preview` | 7,455 B | 2,918 B | 0 B |
| Persistent layout at `/book/42/` | 16,003 B | 6,843 B | 0 B |
| Counter | 6,713 B | 3,074 B | 0 B |
| [Quantity editor](/docs/state-and-events/#derived-values-and-bindings) | 9,600 B | 3,754 B | 54 B |
| [Keyed records](/docs/blocks-and-updates/#editing-server-records) | 15,375 B | 6,682 B | 135 B |
| Account | 16,700 B | 7,244 B | 123 B |
| [Enhanced profile](/docs/form-actions/#progressive-enhancement) | 18,111 B | 8,329 B | 49 B |

The signed-in demo pages include the browser module lifecycle. They also load a shared 1,165 B sign-out listener, measured separately by CI.

Run `perk routes` in the account demo to see the breakdown. Shared modules are cached by URL, so adding the two cold totals would count some files twice. Externally hosted dependencies and unbundled user imports are outside these figures.

`Route::js_bytes` and `Route::css_bytes` expose uncompressed totals for [tests](/docs/testing/#test-prerendered-pages). Measure `perk-payload` in the rendered HTML separately because it depends on the request. The demo's signed-in Alice fixture currently adds 123 B of JSON.

> [!NOTE]
> The router does not compress responses. Enable compression at your reverse proxy or CDN, or add a compression middleware to the axum router yourself. See [Deployment](/docs/deployment/).

## What to measure

When you evaluate a page, check these, in roughly this order:

1. **Does the first response contain the content?** Fetch the page with `curl` and look for the text. If the important text is inside a `load="client"` source, it is not in the HTML.
2. **Does the page need JavaScript?** A static page should report 0 JS bytes. Assert it in a test.
3. **How many upstream calls does a view make?** Count them with a stand-in service, as the demo does.
4. **`sources` and `render` from `Server-Timing`**, under release builds and realistic data.
5. **Payload size.** Look at the `perk-payload` script in the HTML. It should hold only the fields browser-rendered regions read.
6. **Client source requests.** Each `load="client"` source is one `GET {page}/__data.json?__only={name}` request, made the first time its block appears, and again for each new set of `$state` arguments.

## Measuring keyed row updates

For a fixed row template, the renderer takes **O(1) expected time in the number of rows** to look up and update one existing key. Building the index takes O(n) time and space.

- On the web, edit a field on a [keyed state row](/docs/blocks-and-updates/#granularity-and-its-costs) or replace the item at its index with the same key. Perk reconciles inside that one wrapper.
- On iOS and Android, a `<List>` can reuse its row identities for a direct collection loop keyed by `item.id`. A local `$put` or a single-record sync event identifies the record. SwiftUI and Compose observe the changed row independently. This path needs one visible root widget per row, unchanged shared inputs and a continuous sequence of collection versions.

Structural changes, whole snapshots, queries, changes to shared row inputs and rows with independent mounts or data sources can require a full pass. The rendering bound excludes application code, assembling collection snapshots, durable writes, network activity and platform layout.

The following tests measure 100 edits at 10, 1,000 and 10,000 rows. They assert work counts so results do not depend on machine speed. Run them from the workspace root with the browser test dependencies installed and the native toolchains available.

```sh
cargo build --locked -p test-pages
NODE_PATH="$PWD/crates/perk-test/runner/node_modules" node examples/test-pages/tests/editor.cjs
swift test --package-path crates/perk-cli/native/ios --filter KeyedListTests
(cd crates/perk-cli/native/android && ./gradlew :core:test --tests '*KeyedListTest*' --rerun-tasks)
```

## Known costs

These are limits of the current release, not tuning opportunities:

- **Block rendering.** Structural updates generate and compare block HTML. The browser patches compatible nodes and moves keyed rows in place.
- **No minification.** Modules and the runtime ship as generated.
- **In-memory sessions** are a lock-protected map in the process. Contention has not been measured.

The [roadmap](/docs/roadmap/) tracks what is planned.
