---
title: Performance
description: What Perk does for performance by design, how to measure your own pages, and what one comparison has actually measured.
section: Guides
order: 502
---

Perk makes a few structural choices that should keep pages fast: HTML that reads correctly without JavaScript, no JavaScript at all on pages that do not need it, server data loaded concurrently and once, and a native render function instead of a JavaScript engine on the server. This guide explains those choices, shows how to measure your own pages, and is plain about what has and has not been measured.

## Honest status

The [route report](#javascript-per-route) measures the generated JavaScript for a cold visit. Response times and embedded data depend on the request.

Compiling templates to native Rust is an architectural choice. One comparison has been run, and it is written up with the method beside the figures: [Compared](/benchmark/). It is a single run on one machine, with the server pinned to one core. It is not a leaderboard, and it does not replace measuring your own pages with the tools on this page.

On 13 December 2026, release builds of Perk 0.4.0, Axum 0.8.9, Actix Web 4.23, Go 1.22 net/http, Node 22's http module, Fastify 5.12, Express 5.3, SvelteKit 3.5.2 and Next.js 16.5.1 answered the same three routes. Perk's prerendered page did 120,850 requests per second. A 100-row catalog rendered on every request did 29,945, and peak resident memory during that run was 5.4 MB. Axum, writing that catalog with a string buffer, did 101,653 requests per second at 4.2 MB. Express did 9,376 at 130.5 MB. SvelteKit, rendering with Svelte, did 2,459 at 204.5 MB. Next.js, rendering with React, did 272 at 270.4 MB. The [comparison](/benchmark/) has every figure.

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

The [browser budget check](https://github.com/nicholas-johnson/perk/blob/v0.9.0/.github/scripts/browser-budget.py) measures a cold visit to each example. It counts each JavaScript URL once, estimates gzip per file and measures the inline JSON separately. These figures were measured on Perk 0.9.0 with development tools disabled.

| Example | JavaScript | Gzip estimate | Inline JSON |
| --- | ---: | ---: | ---: |
| Article, login or receipt | 0 B | 0 B | 0 B |
| [Streamed activity](/docs/server-loading/#ordered-html-streaming) | 0 B | 0 B | 0 B |
| Client-loaded activity | 8,496 B | 4,034 B | 0 B |
| [Navigation demo](/docs/pages-and-routes/#client-navigation) at `/preview` | 7,455 B | 2,918 B | 0 B |
| Persistent layout at `/book/42/` | 16,121 B | 6,792 B | 0 B |
| Counter | 6,836 B | 2,983 B | 0 B |
| [Quantity editor](/docs/state-and-events/#derived-values-and-bindings) | 10,157 B | 3,732 B | 54 B |
| [Keyed records](/docs/blocks-and-updates/#editing-server-records) | 15,534 B | 6,616 B | 135 B |
| Account | 12,759 B | 5,261 B | 123 B |
| [Enhanced profile](/docs/form-actions/#progressive-enhancement) | 14,168 B | 6,382 B | 49 B |

Run `perk routes` in the account demo to see the breakdown. The account page uses a 4,885 B entry module, 5,769 B of core runtime and 2,119 B of client loading code. The profile page opts into a 3,630 B form module. Shared modules are cached by URL, so adding the two cold totals would count some files twice. Externally hosted dependencies and unbundled user imports are outside these figures.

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

## Known costs

These are limits of the current release, not tuning opportunities:

- **Block rendering.** The browser still generates and compares block HTML. It patches compatible nodes and moves keyed rows in place. Large blocks can still be expensive to update.
- **No minification.** Modules and the runtime ship as generated.
- **In-memory sessions** are a lock-protected map in the process. Contention has not been measured.

The [roadmap](/docs/roadmap/) tracks what is planned.
