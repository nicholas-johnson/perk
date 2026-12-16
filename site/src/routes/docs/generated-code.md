---
title: Generated code
description: An annotated walk through what the compiler emits for a page, the manifest, the source API and asset names.
section: Reference
order: 605
---

The compiler's output is ordinary Rust and JavaScript that you can read. Reading it is the fastest way to answer questions such as "how many times does this page call the accounts service?" or "what does the browser receive?". This page walks through a real compiled page, then the application-wide parts of `perk_generated.rs`.

## Where to find it

`build.rs` writes everything into Cargo's `OUT_DIR` for your crate, which lives under `target/`:

```bash
find target -name perk_generated.rs
ls "$(dirname "$(find target -name perk_generated.rs | head -1)")/perk_assets"
```

The Rust file is a single module tree with no formatting applied; run it through `rustfmt` if you want to read it comfortably. The `perk_assets` directory holds the browser modules, the runtime and the stylesheets. You can also call [`compile_page`](/docs/compiler-api/#compile-page) on one page's source and print the result.

## A page to compile

Here is a cut-down account page: a greeting from a server-loaded source, a button that toggles an editor, and the editor form. Open the two panels under the sample to see the output this site's build produced from it with the real compiler. The rest of this page quotes from that output.

```perk title=profile.perk
<script>
  import { account } from "$sources";
  let editing = $state(false);
</script>

<title>Profile</title>

<DataSource source={account} load="server" let:data>
  <h1>Hello, {data.displayName}</h1>
  <button onclick={() => editing = !editing}>Edit</button>
  {#if editing}
    <form method="post" action="/account/profile">
      <input name="name" value={data.displayName} />
      <button>Save</button>
    </form>
  {/if}
</DataSource>

<style>
  h1 { margin: 0; }
</style>
```

## The Rust render function

Each page becomes a module, `page_<stem>`. When the whole application is compiled, the module also gets two constants with the hashed asset URLs:

```rust partial
pub mod page_profile {
const CSS: &[&str] = &["/_perk/assets/profile.1a2b3c4d.css"];
const JS: Option<&str> = Some("/_perk/assets/profile.5e6f7a8b.js");
pub struct Params {
}
fn args_account(__input: &::perk::RouteInput, params: &Params) -> ::perk::Args { /* … */ }
static BROWSER_account: ::perk::Shape = /* … */;
static DATA_account: ::perk::Shape = /* … */;
pub async fn render(ctx: &::perk::RequestContext<crate::AppState>, __input: &::perk::RouteInput)
    -> ::std::result::Result<::perk::Page, ::perk::Error> { /* … */ }
pub fn render_boxed<'a>(/* … */) -> ::perk::BoxFut<'a, ::std::result::Result<::perk::Page, ::perk::Error>> { /* … */ }
pub async fn data(ctx: &::perk::RequestContext<crate::AppState>, __input: &::perk::RouteInput)
    -> ::std::result::Result<::perk::Data, ::perk::Error> { /* … */ }
pub fn data_boxed<'a>(/* … */) -> ::perk::BoxFut<'a, ::std::result::Result<::perk::Data, ::perk::Error>> { /* … */ }
}
```

The hashes above are illustrative. `Params` has one `String` field per route `[param]`; this page has none. `RouteInput` carries the request's route parameters and query string. Each source gets an `args_<name>` function that starts from the query string, lays the route parameters over it, then the page's `args={{ … }}`. The two `Shape`s say which fields of the view browser code reads (`BROWSER_`) and which any template reads (`DATA_`). A page that loads no sources has no `data` function. `render` runs in five steps.

### 1. Load server sources

```rust partial
let params = Params {  };
let __t0 = ::std::time::Instant::now();
let (src_account,) = ::perk::__private::try_join!(
    ::perk::resolve(crate::sources::account, "account", ctx, args_account(__input, &params))
)?;
let __sources_time = __t0.elapsed();
```

Every source the page loads with `load="server"` is listed once, in the order the page first uses it, and called through `try_join!`. `perk::resolve` calls a resolver with or without an args struct, deserializing the args first; a malformed argument is a `400`. Independent reads start together, each source runs exactly once per request however many times the template reads it, and the first error aborts the render. The resolver path comes from the `sources_module` setting, `crate::sources` by default. Pages with no server sources skip the `try_join!` line.

### 2. Write the HTML

```rust partial
let mut out = ::std::string::String::with_capacity(4096);
{ let v_data = &src_account;
    out.push_str("\n  <h1>Hello, ");
    ::perk::js::text(&mut out, &::perk::js::ToJs::to_js(&v_data.display_name));
    out.push_str("</h1>\n  <button data-perk-on=\"click:h0\">Edit</button>\n  <!--perk:b5-->");
```

Things to notice:

- **Bindings.** `let:data` becomes a local `v_data` borrowing the loaded value. Loop items become `v_item` and so on.
- **Field names.** `data.displayName` becomes `v_data.display_name`: the compiler converts camelCase segments to snake_case, and prefixes Rust keywords with `r#`, so `data.type` reads `v_data.r#type`.
- **Escaping.** Every interpolation goes through `perk::js::text`, every bound attribute through `perk::js::attr`. Both apply the rules in [JS value semantics](/docs/js-value-semantics/).
- **Literal coalescing.** Adjacent literal writes are merged into one `push_str`, so the closing `</h1>`, the whole button and the block marker are a single call.
- **Handlers.** `onclick={…}` never runs in Rust. It becomes `data-perk-on="click:h0"`, naming handler `h0` in the browser module.
- **Blocks.** The `{#if editing}` reads state, so it is a [block](/docs/blocks-and-updates/). Its initial HTML is written between `<!--perk:b5-->` and `<!--/perk:b5-->`, where `b5` is the node's id.

### 3. Render blocks with their initial state

```rust partial
if (::perk::js::Val::Bool(false)).truthy() {
    out.push_str("\n    <form method=\"post\" action=\"/account/profile\"><input type=\"hidden\" name=\"_csrf\" value=\"");
    ::perk::js::escape_into(&mut out, &ctx.csrf_token());
```

On the server, `editing` is always its initial value, so the condition is the literal `false`. The branch is still compiled, behind a condition that is always false. Every `<form method="post">` gets a hidden `_csrf` field straight after its start tag.

### 4. Build the handoff payload

```rust partial
static BROWSER_account: ::perk::Shape =
    ::perk::Shape::Fields(&[("displayName", "display_name", ::perk::Shape::Whole)]);

let __payload = {
    use ::perk::__private::serde_json::{Map, Value, to_value};
    let mut s = Map::new();
    s.insert("account".into(), ::perk::project(&to_value(&src_account)?, &BROWSER_account));
    let mut p = Map::new();
    p.insert("s".into(), Value::Object(s));
    p.insert("csrf".into(), Value::String(ctx.csrf_token()));
    Some(::perk::js::html_safe_json(&Value::Object(p)))
};
```

Block `b5` reads `data.displayName`, and the browser will render it when `editing` becomes true. The compiler therefore sends that field, and only that field, under `s.account`. `project` looks the field up as `displayName` and then as `display_name`, and writes it under the template's name. If a browser-rendered region read `data` as a whole, the entire view would be serialised instead. Because the block contains a `POST` form, the CSRF token travels too, as `csrf`. A page with no browser-rendered reads of server data gets `let __payload: Option<String> = None;`. See [Handoff payload](/docs/handoff-payload/).

### 5. Wrap the document and report timings

```rust partial
let html = ::perk::document("Profile", CSS, &out, __payload.as_deref(), JS);
Ok(::perk::Page { html, sources_time: __sources_time, render_time: __t1.elapsed() })
```

The `<title>` was rendered into the page's `Head` rather than the body, and [`document_with`](/docs/runtime-api/#document) writes it into `<head>`. The two durations become the `Server-Timing` header; see [Performance](/docs/performance/).

## The browser module

A page gets a module only if it has a block, a handler, or leftover script code. Otherwise `JS` is `None` and the page has no `<script>` tag at all.

```js partial
import { state, start } from "./runtime.70c435b7.js";
const $s = state({ "editing": false });
start($s, {
  events: ["click"],
  blocks: {
    b5: { deps: ["editing"], render: (c, r) => { const { data } = c; let h = ""; /* … */ return h; } },
  },
  handlers: {
    h0: (c) => { const { data } = c; return (() => $s.editing = !$s.editing); },
  },
  ssr: {
    b5: (P) => ({ data: P.s["account"] }),
    h0: (P) => ({  }),
  },
});
```

| Part | Purpose |
|---|---|
| `state({…})` | The reactive store, a `Proxy` seeded with each `$state` initial value. Assigning a different value schedules an update. |
| page script | Any script lines other than `$sources` imports, component imports and `$state` declarations, copied after the store with state names rewritten to `$s.name`. |
| `events` | Every event type a handler uses. The runtime adds one capturing listener per type on `document` and dispatches by `data-perk-on`. |
| `blocks` | One entry per block: `deps` lists the state it reads; `render(c, r)` returns its HTML from scope `c`. A client source block also has `source` and `bind`. |
| `handlers` | Factories: given a scope, return the handler function. Your handler code is copied as written, with state names rewritten. |
| `ssr` | For each server-rendered block or handler, how to rebuild its scope from the payload `P`. This is why `b5` can render without fetching `account`. |

At start-up the runtime walks the comment markers, adopts each server-rendered block with its `ssr` scope, and fetches any client sources the server left a loading placeholder for. When `editing` changes, it re-renders every block whose `deps` include it. Blocks created by the browser get runtime ids such as `i3`, and their handlers ids such as `#4`, so they never collide with the compiler's `b`/`h` keys.

## The data function

A page that loads sources also gets `data`, which serves `GET /profile/__data.json`. It runs the same resolvers with the same args, concurrently, and projects each view with its `DATA_` shape:

```rust partial
const SOURCES: &[&str] = &["account", "activity"];
const SERVER_SOURCES: &[&str] = &["account"];
pub async fn data(ctx: &::perk::RequestContext<crate::AppState>, __input: &::perk::RouteInput)
    -> ::std::result::Result<::perk::Data, ::perk::Error> {
    // `?__only=a,b` must name sources in SOURCES; without it, SERVER_SOURCES run.
    let (d_account, d_activity) = ::perk::__private::try_join!(
        async { if __want("account") { /* resolve, then project with DATA_account */ } else { Ok(None) } },
        async { if __want("activity") { /* resolve, then project with DATA_activity */ } else { Ok(None) } },
    )?;
    // …builds {"s": {...}} from the sources that ran.
}
```

See [The data endpoint](/docs/data-sources/#the-data-endpoint) for the HTTP contract.

## A native screen

`account.native.perk` becomes `pub mod native_account`, beside `page_account`. It has no `render`, no `BROWSER_` shapes and no JavaScript. It has `DOCUMENT` (the widget tree, initial `$state` and style, as one JSON string), `struct State` of `perk::js::Val<'static>` fields, `initial_state()`, and, when the screen loads a source, `data` projected through that screen's own `DATA_` constants. A field the web template reads and the screen does not is absent from those constants.

On the manifest, a path with both views keeps one `Route`. Its `data` is the web endpoint and its `native_data` is the screen's. `screens` lists every phone screen, and `native_data` lists endpoints for screens that have no web page. See [Native screens](/docs/native-screens/#what-the-compiler-emits).

## The rest of perk_generated.rs

After the page modules comes `manifest()`. This is the account demo's, from `examples/account-demo`:

```rust partial
pub fn manifest() -> ::perk::Manifest<crate::AppState> {
    ::perk::Manifest {
        routes: vec![
            ::perk::Route { path: "/account", params: &[], optional: &[], trailing_slash: "never", error_pages: vec![], prerender: false, render: page_account::render_boxed, data: Some(page_account::data_boxed), native_data: None, js_bytes: 8938, css_bytes: 849 },
            ::perk::Route { path: "/article", params: &[], optional: &[], trailing_slash: "never", error_pages: vec![], prerender: true, render: page_article::render_boxed, data: None, native_data: None, js_bytes: 0, css_bytes: 666 },
            // …
        ],
        assets: vec![
            ::perk::Asset { path: "/_perk/assets/account.a8714854.js", content_type: "text/javascript; charset=utf-8",
                body: include_str!(concat!(env!("OUT_DIR"), "/perk_assets/account.a8714854.js")) },
            // …
        ],
    }
}
```

- **`params`** lists the route's `[param]` names in path order; **`data`** is `None` for a page that loads no sources, so it has no web `__data.json`. **`native_data`** is the phone screen's endpoint when the same path has a `.native.perk` that loads a source. The manifest also has `screens`, `native_data` for phone-only screens, and `native_not_found`.
- **`manifest()`** is what you pass to [`App::new`](/docs/runtime-api/#app). `js_bytes` counts the page module plus the runtime, uncompressed.
- **Assets** are embedded with `include_str!`, so the binary carries them and serves them from memory.

## Asset names

Asset files are named `<stem>.<hash>.<ext>`. The stem is the page path relative to the routes directory with every non-alphanumeric character replaced by `_`, so `docs/getting-started.perk` gives `docs_getting_started`. The hash is the top 32 bits of a 64-bit FNV-1a hash of the final file contents, as 8 hex digits. The compiler shares core, loading, lifecycle, form and navigation modules across the pages that use them. Since a name changes whenever the contents do, the router can serve `/_perk/assets/` with a one-year `immutable` cache lifetime.
