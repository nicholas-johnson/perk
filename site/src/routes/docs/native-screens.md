---
title: Native screens
description: A .native.perk file is the phone screen for the same route as the web page. One description for Android and iOS, a separate field projection, and the same session store.
section: Core concepts
order: 207
---

A route can have two views. `src/routes/work/[slug].perk` is the web page: Rust writes its first HTML, and a browser module updates the blocks that read `$state`. `src/routes/work/[slug].native.perk` is the phone screen for that same path. Android and iOS share that one screen. The server is not a third design. It hosts the data both clients call, and it compiles the web view.

An unmarked `.perk` file stays a web page. Nothing in an existing app has to change until a screen exists.

The word *native* on this page means the phone. A web page's render function is still ordinary Rust; that is a different use of the word, and the [introduction](/docs/introduction/) uses it that way.

There is no Android or iOS shell in this release, and nothing draws the screen. The compiler checks the file and emits a widget document plus a state struct. A host that paints those widgets is a later piece.

## The same path, a second file

The URL comes from the shared stem. `account.native.perk` is `/account`, the same route as `account.perk`. `blog/[slug].native.perk` is `/blog/{slug}`. The two files cannot drift into two URLs.

| File | What it is |
| --- | --- |
| `work/[slug].perk` | The web page. An HTML route. |
| `work/[slug].native.perk` | The phone screen for `/work/{slug}`. Not an HTML route of its own. |
| `reader.native.perk` | A phone-only screen at `/reader`. There is no web page, and `GET /reader` is a 404. |
| `queue.perk` | A web-only page. Absent from the screen table. |
| `layout.native.perk` | Wraps phone screens in that directory. A web `layout.perk` does not wrap them. |
| `404.native.perk` | The phone's not-found screen, as JSON on the manifest. Not a route. It sits directly in `src/routes`, like [`404.perk`](/docs/pages-and-routes/#not-found-and-other-errors). |

A route may omit either file. `perk routes` prints a clients column: `web`, `native`, or `web, native`. A phone-only screen is listed as mode `screen` and ships no JavaScript and no CSS. See [CLI](/docs/cli/#perk-routes).

## A screen

The template uses a small set of widgets: `Screen`, `Stack`, `Row`, `Text`, `Image`, `List`, `Button`, `TextField` and `Scroll`. Those names are reserved on the web too, so a web component cannot be called `Screen`.

```perk partial title=src/routes/work/[slug].native.perk
<script>
  import { chapters } from "$sources";
  let sort = $state("new");
</script>

<Screen>
  <DataSource source={chapters} load="client" args={{ sort }} let:data>
    {#each data.items as chapter}
      <Row href={chapter.path}><Text>{chapter.title}</Text></Row>
    {/each}
  </DataSource>
  <Button onclick={() => sort = "title"}>Title</Button>
</Screen>

<style>
  Screen { padding: 16; }
  Text.title { role: title; }
</style>
```

`load` is still required on `<DataSource>`, as on the web. A sort that changes which rows the resolver returns is an argument. A sort that only reorders a list already on screen is `$state` and may exist on one client only.

The web file is unchanged and can keep a richer template, including `{@html}`, that reads fields the phone never mentions.

## What a screen may contain

The script may import sources, import native components, and declare `$state` with a primitive literal. Anything else in the script is an error. Logic both clients must agree on is a derived field or an [action](/docs/form-actions/), not a shared script.

A handler is an assignment to `$state`. The right-hand side is the [template expression language](/docs/expressions/).

```perk partial
<Button onclick={() => sort = "title"}>Title</Button>
<Button onclick={() => count += 1}>More</Button>
<Button onclick={() => count++}>One</Button>
```

`formatDate(sort)`, a block body, and any other JavaScript are rejected. On the web, handlers stay arbitrary JavaScript and stay in the browser.

HTML tags, `{@html}`, `<style global>`, and `export const prerender` are rejected. A `<slot>` belongs in `layout.native.perk` or a native component.

`<style>` is not CSS. A selector is one widget, or a widget and a class (`Text.title`). Each declaration is `name: value;` and ends with a semicolon. Combinators, pseudo-classes and `@media` are web CSS, and web CSS is not converted. A web page's stylesheet may still use custom properties; the phone style language does not ask it to.

## Components and links stay on their own side

A web page imports `$lib/Header.perk`. A phone screen imports `$lib/Header.native.perk`. Importing the other client's file is an error, and inlining an HTML component into a screen is an error, because the screen would then contain tags it cannot draw.

A static `href` to a path only the other client has is a compile error. `/queue` from a screen, when `queue.perk` exists and `queue.native.perk` does not, fails the build. The same check runs from a web page toward a phone-only screen. A link the compiler cannot match to a route, including an external URL, is left alone. The check reads a static `href`, not a form `action`.

## One resolver, one projection per view

Sources stay in `crate::sources`. The phone does not link that crate. Both of its loads are HTTP against the same `__data.json` the browser already calls:

- `load="server"` is data the screen wants before it can show rows.
- `load="client"` is data it wants after a tap, or again when a `$state` argument changes.

`GET {route}/__data.json` takes `__client`. Absent and `web` are the web view's projection, so existing callers stay on the shape they have. `native` is the screen's projection. Anything else is `400` with `unknown client`. A client the route has no view for is also `400`: `this route has no native view`, or `this route has no web view`.

The web handoff payload keeps using the web template's reads. A field the phone reads and the web page does not stays out of the HTML and out of the web `__data.json`. This is a payload boundary. Anyone who can call the endpoint can request the other shape. A field that must not leave the server has to be unread by every view, or refused inside the resolver.

A prerendered route's static `__data.json` is the web shape, and only when the query has no `__only`. `__client=native` always runs live. A phone-only screen that loads a source gets an endpoint and no HTML route. A screen that loads nothing has no endpoint. A screen that loads a source cannot be part of a `[build] output = "static"` site, for the same reason a client load cannot: it needs the server.

## The same session

Sign-in is one action. The browser posts the form with the cookie, the origin check and the CSRF token, and gets a `303`. The phone names itself and posts the same fields:

```http
POST /login HTTP/1.1
content-type: application/x-www-form-urlencoded
perk-client: native

user=alice
```

The response is `200` JSON, not a redirect:

```json
{"redirect":"/account","token":"5f0c…e91a"}
```

`token` is the session id from the same store, after the usual rotation. The phone sends it back as `Authorization: Bearer 5f0c…e91a`. That header wins over the cookie when both are present. The token is not attached to cross-site requests the way a cookie is, so the origin check and the CSRF field are skipped for `Perk-Client: native`. A browser form is unchanged.

Errors on that post are JSON, including `401`. There is no redirect to `/login`. A missing session on `__data.json` was already a JSON `401`. See [Sessions](/docs/sessions/#the-phone) and [Form actions](/docs/form-actions/#a-phone-client).

## What the compiler emits

A screen becomes `pub mod native_<stem>`, next to `page_<stem>` for the web view. The stem is the shared route path with every character that is not a letter or digit replaced by `_`, so both files of `/work/{slug}` use `work__slug_`.

The module holds:

- `DOCUMENT`, a JSON string with `state` (each `$state` initial value), `style` (the screen's style text), and `tree` (widgets, `if`, `each`, and `source` nodes).
- `State` and `initial_state()`, with one `perk::js::Val<'static>` field per `$state` binding.
- `data` and `data_boxed`, when the screen loads a source, projected through that screen's `DATA_` shapes. There is no `render` and no JavaScript.

The manifest lists every screen, including ones that share a path with a web page:

```rust partial
::perk::Screen { path: "/work/{slug}", params: &["slug"], document: native_work__slug_::DOCUMENT }
```

`Route::native_data` is the screen's data function when that path also has a web page. A phone-only screen that loads a source is a `NativeData` entry instead, and it is not in `routes`. `native_not_found` is the JSON from `404.native.perk`. See [Runtime API](/docs/runtime-api/#compiled-output-types) and [Generated code](/docs/generated-code/#a-native-screen).

`perk::host_html(DOCUMENT)` draws the document in HTML. `perk::swiftui(DOCUMENT)` and `perk::compose(DOCUMENT)` print the same tree as SwiftUI and Jetpack Compose. Those targets are a phone shell for Perk screens. A reader built as a web page stays a web page.
