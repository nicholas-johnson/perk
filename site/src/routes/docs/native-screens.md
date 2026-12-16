---
title: Native screens
description: A .native.perk file is the phone screen for the same route as the web page. perk native builds those screens into an iOS app and an Android app whose widgets are SwiftUI and Jetpack Compose views.
section: Core concepts
order: 207
---

A route can have two views. `src/routes/work/[slug].perk` is the web page: Rust writes its first HTML, and a browser module updates the blocks that read `$state`. `src/routes/work/[slug].native.perk` is the phone screen for that same path. Android and iOS share that one screen. The server is not a third design. It hosts the data both clients call, and it compiles the web view.

An unmarked `.perk` file stays a web page. Nothing in an existing app has to change until a screen exists.

The word *native* on this page means the phone. A web page's render function is still ordinary Rust; that is a different use of the word, and the [introduction](/docs/introduction/) uses it that way.

`perk native` builds the screens into a phone app for iOS and for Android. SwiftUI and Jetpack Compose provide the app shell, navigation and built-in controls. The native runtime requires no browser or JavaScript engine. The [phone app tutorial](/tutorials/phone-app/) builds one from an empty directory, and [CLI](/docs/cli/#perk-native) lists the commands.

Perk’s design leaves room for any view or service available to a native app. A native app could present a WebView at any size and retain control of navigation and lifecycle. The [WebView widget is proposed](/docs/roadmap/#what-runs-where). It is not available in the current screen schema.

## The same path, a second file

The compiler pairs web and native views by public route pattern. [Route groups and layout resets](/docs/pages-and-routes/#route-groups-and-layout-resets) can put the two files in different directories. Swift and Kotlin match `[id=int]`, `[name=alpha]` and `[id=uuid]` with the same precedence as Rust. A trailing slash selects the same screen. `account.native.perk` is `/account`, the same route as `account.perk`. `blog/[slug].native.perk` is `/blog/{slug}`. The two files cannot drift into two URLs.

| File | What it is |
| --- | --- |
| `work/[slug].perk` | The web page. An HTML route. |
| `work/[slug].native.perk` | The phone screen for `/work/{slug}`. Not an HTML route of its own. |
| `index.native.perk` | The screen at `/`, where the app opens. An app needs this one. |
| `reader.native.perk` | A phone-only screen at `/reader`. There is no web page, and `GET /reader` is a 404. |
| `queue.perk` | A web-only page. Absent from the screen table. |
| `layout.native.perk` | Wraps phone screens in that directory. A web `layout.perk` does not wrap them. |
| `404.native.perk` | The phone's not-found screen. Not a route. It sits directly in `src/routes`, like [`404.perk`](/docs/pages-and-routes/#not-found-and-other-errors). |

A route may omit either file. `perk routes` prints a clients column: `web`, `native`, or `web, native`. A phone-only screen is listed as mode `screen` and ships no JavaScript and no CSS. See [CLI](/docs/cli/#perk-routes).

## A screen

This is the to-do list from `examples/todos`. It loads one source, keeps one piece of `$state`, and posts to four [actions](/docs/form-actions/).

```perk partial title=src/routes/index.native.perk
<script>
  import { list } from "$sources";
  let draft = $state("");
</script>

<Screen title="Todos">
  <DataSource source={list} load="server" let:data>
    <Row class="add">
      <TextField bind:value={draft} placeholder="What needs doing?" label="New task" />
      <Button class="add" action="/add" fields={{ text: draft }} disabled={draft === ""}>Add</Button>
    </Row>
    <List>
      {#each data.items as item (item.id)}
        <Row class="task">
          <Button class="mark" action="/toggle" fields={{ id: item.id }} label={item.toggleLabel}>{#if item.done}✓{:else}○{/if}</Button>
          <Text class="open">{item.text}</Text>
          <Button class="mark" action="/delete" fields={{ id: item.id }} label={item.deleteLabel}>×</Button>
        </Row>
      {/each}
    </List>
    <Text class="left">{data.leftLabel}</Text>
  </DataSource>
</Screen>

<style>
  Screen { padding: 16; gap: 12; }
  Row { gap: 8; align: center; }
  TextField { grow: 1; }
  Button.add { background: accent; }
  Button.mark { background: none; }
  Text.open { grow: 1; }
  Text.left { role: caption; color: secondary; }
</style>
```

`load` is still required on `<DataSource>`, as on the web. The web file is unchanged and can keep a richer template, including `{@html}`, that reads fields the phone never mentions.

## Widgets

There are nine. The set is closed, and so is each widget's list of attributes, so a screen that compiles is a screen both phones can draw. The names are reserved on the web too: a web component cannot be called `Screen`.

| Widget | Attributes | What it is |
| --- | --- | --- |
| `<Screen>` | `title`, `class` | The whole screen, once, around everything else. Its children stack from the top. `title` goes in the navigation bar. |
| `<Stack>` | `class` | Children one under another. |
| `<Row>` | `href`, `class` | Children side by side. With `href`, pressing the row opens that screen. |
| `<Text>` | `class` | Text and `{expressions}`. It holds no widgets. |
| `<Image>` | `src`, `alt`, `class` | A picture from the server or from a full URL. `src` is required. `alt` is what a screen reader says. |
| `<List>` | `class` | A scrolling list with the platform's rows and dividers. Pulling it down loads the screen's data again. |
| `<Scroll>` | `class` | Scrolls its children when they are taller than the screen. |
| `<Button>` | `onclick`, `href` or `action` with `fields`; `disabled`, `label`, `class` | A press. It does one of three things, described below. `label` is what a screen reader says for a button whose content is a symbol. |
| `<TextField>` | `bind:value`, `value`, `oninput`, `placeholder`, `label`, `kind`, `class` | One line of typing. `kind` is `text`, `email`, `number`, `password` or `url`: it picks the keyboard, and `password` hides the text. |

A `<Button>`, `<List>`, `<Scroll>` or `<TextField>` cannot go inside a `<Button>`: a press has one target.

## What a screen may contain

The script may import sources, import native components, and declare `$state` with a literal string, number, boolean, null, array or object. Anything else in the script is an error. Logic both clients must agree on is a derived field or an [action](/docs/form-actions/), not a shared script.

The template takes `{expr}`, `{#if}`, `{#each}` and `<DataSource>`, as on the web, in the [template expression language](/docs/expressions/). HTML tags, `{@html}`, `<style global>` and `export const prerender` are rejected. A `<slot>` belongs in `layout.native.perk` or a native component.

### A press and typing

There are two events. `onclick` on a `<Button>` assigns `$state`. `oninput` on a `<TextField>` is given the field's text and assigns it:

```perk partial
<Button onclick={() => count += 1}>More</Button>
<Button onclick={() => sort = "title"}>By title</Button>
<TextField value={name} oninput={(text) => name = text} />
```

Use `<TextField bind:value={name} />` for the same edit as the last line. The compiler generates the value and input action together. The target must be a single writable state variable. Even with a number keyboard, native text fields emit strings.

A handler is one assignment to `$state`: `=`, `+=`, `-=`, `*=` or `/=` with a template expression on the right, or `++` or `--`. `formatDate(sort)`, a block body and any other JavaScript are rejected, because native handlers use Perk’s expression evaluator. On the web, handlers stay arbitrary JavaScript and stay in the browser.

A `<Button>` does one thing. Besides `onclick`:

- `href="/work/{item.slug}"` opens a screen. A path that has no screen, and a full URL, open in the phone's browser.
- `action="/add"` posts to that [action](/docs/form-actions/), with `fields` as the form's fields: `fields={{ id: item.id, text: draft }}`.

While a post is on its way, the screen's buttons do not take a second press.

### Style

`<style>` is not CSS. A selector is one widget, or a widget and a class (`Text.title`). Each declaration is `name: value;`. Sizes are plain numbers: points on iOS, density-independent pixels on Android.

| Property | Values |
| --- | --- |
| `padding` | One number for every side, two for top and bottom then left and right, or four for top, right, bottom, left |
| `gap` | The space between a container's children |
| `width`, `height`, `radius` | A number |
| `grow` | A share of the space left over in a `<Row>` or `<Stack>`: `grow: 1;` |
| `align` | `start`, `center`, `end` or `stretch`, across the container |
| `justify` | `start`, `center`, `end` or `between`, along the container |
| `role` | `title`, `heading`, `body` or `caption`: the platform's text style for that job |
| `weight` | `regular`, `medium` or `bold` |
| `decoration` | `none`, `strikethrough` or `underline` |
| `color` | `primary`, `secondary`, `accent`, `danger`, `success` or `inverse` |
| `background` | `none`, `surface`, `raised`, `accent`, `danger` or `success` |

Colours are names, not values. Each phone gives a name its own light and dark colour, so a screen follows the system's dark mode without a second set of rules. `accent` is `[native] accent` from [`perk.toml`](/docs/configuration/). Text sizes follow the size the user chose in the phone's settings.

Combinators, pseudo-classes and `@media` are web CSS, and web CSS is not converted.

## Components and links stay on their own side

A web page imports `$lib/Header.perk`. A phone screen imports `$lib/Header.native.perk`. Importing the other client's file is an error, and inlining an HTML component into a screen is an error, because the screen would then contain tags it cannot draw.

A static `href` to a path only the other client has is a compile error. `/queue` from a screen, when `queue.perk` exists and `queue.native.perk` does not, fails the build. The same check runs from a web page toward a phone-only screen. A link the compiler cannot match to a route, including an external URL, is left alone. The check reads a static `href`, not a form `action`.

## One resolver, one projection per view

Sources stay in `crate::sources`. The phone does not link that crate. Both of its loads are HTTP against the same `__data.json` the browser already calls:

- `load="server"` is data the screen needs before it can show anything. The app fetches it before the screen appears, and shows a spinner until then.
- `load="client"` is data the screen wants after it is showing. It has a loading row of its own, and it loads again when a `$state` value in its `args` changes.

`GET {route}/__data.json` takes `__client`. Absent and `web` are the web view's projection, so existing callers stay on the shape they have. `native` is the screen's projection. Anything else is `400` with `unknown client`. A client the route has no view for is also `400`: `this route has no native view`, or `this route has no web view`.

The web handoff payload keeps using the web template's reads. A field the phone reads and the web page does not stays out of the HTML and out of the web `__data.json`. This is a payload boundary. Anyone who can call the endpoint can request the other shape. A field that must not leave the server has to be unread by every view, or refused inside the resolver.

A prerendered route's static `__data.json` is the web shape, and only when the query has no `__only`. `__client=native` always runs live. A phone-only screen that loads a source gets an endpoint and no HTML route. A screen that loads nothing has no endpoint. A screen that loads a source cannot be part of a `[build] output = "static"` site, for the same reason a client load cannot: it needs the server.

## The same session

Sign-in is one action. The browser posts the form with the cookie, the origin check and the CSRF token, and gets a `303`. The phone names itself and posts the same fields:

```http
POST /login HTTP/1.1
content-type: application/x-www-form-urlencoded
perk-client: native
perk-app-version: 1.0.0

user=alice
```

The response is `200` JSON, not a redirect:

```json
{"redirect":"/account","token":"5f0c…e91a"}
```

`token` is the session id from the same store, after the usual rotation. The app keeps it in the Keychain on iOS and in Keystore-encrypted storage on Android, and sends it back as `Authorization: Bearer 5f0c…e91a`. That header wins over the cookie when both are present. The token is not attached to cross-site requests the way a cookie is, so the origin check and the CSRF field are skipped for `Perk-Client: native`. A browser form is unchanged.

Any action can hand out a token, not only sign-in. The to-do example opens an anonymous session in its first `/add`, and that phone's list is kept under it.

Errors on that post are JSON, including `401`. There is no redirect to `/login`. A missing session on `__data.json` was already a JSON `401`. See [Sessions](/docs/sessions/#the-phone) and [Form actions](/docs/form-actions/#a-phone-client).

## What the app does

The app holds its screens. `perk native` puts every screen's document in the app, so a screen opens without asking the server what it looks like, and a new screen reaches users with a new release of the app.

| When | The app |
| --- | --- |
| It opens | Shows the screen at `/`. |
| A `<Row href>` or `<Button href>` is pressed | Pushes that screen, with the platform's back button and swipe. A path with no screen, and a full URL, open in the phone's browser. |
| A screen opens | Starts from its initial `$state` and loads its data fresh. |
| An action answers | Stores the `token`, then follows `redirect`: to a screen under this one it goes back, and any other screen takes this one's place. |
| An action answers `400` | Shows the message, or a form's field errors, in an alert. |
| The server answers `401` | Opens the screen at `[server] login_path` in place of the one that needed a user. |
| A load fails | Shows the reason and a Retry button. |
| A source answers `404` | Shows `404.native.perk`, or a plain not-found screen. |
| The user goes back, or returns to the app | Loads the front screen's data again and keeps its `$state`. |
| The app is older than `[native] min_version` | Shows a screen that says to update. See below. |

A released app only talks to an `https://` server. A debug app from `perk native run` may also talk to `perk dev` on the machine that built it.

Every widget is the platform's own, so labels are read by VoiceOver and TalkBack, text follows the user's size setting, and right-to-left languages mirror the layout.

### Turning old apps away

A released app keeps running after the server changes. When a server can no longer answer an old app, set the oldest version it accepts:

```toml title=perk.toml
[native]
version = "1.3.0"
min_version = "1.2.0"
```

The app sends its version as `Perk-App-Version`. An app below `min_version` gets `426` with JSON, and shows its user a screen that says to update. A browser is never checked. `PERK_NATIVE_MIN_VERSION` sets it at start-up without a rebuild.

## What the compiler emits

A screen becomes `pub mod native_<stem>`, next to `page_<stem>` for the web view. The stem is the shared route path with every character that is not a letter or digit replaced by `_`, so both files of `/work/{slug}` use `work__slug_`.

The module holds:

- `DOCUMENT`, a JSON string with `v` (the document format's version, now 1), `state` (each `$state` initial value), `style` (the style rules) and `tree` (widgets, `if`, `each`, and `source` nodes).
- `State` and `initial_state()`, with one `perk::js::Val<'static>` field per `$state` binding.
- `data` and `data_boxed`, when the screen loads a source, projected through that screen's `DATA_` shapes. There is no `render` and no JavaScript.

The manifest lists every screen, including ones that share a path with a web page:

```rust partial
::perk::Screen { path: "/work/{slug}", params: &["slug"], document: native_work__slug_::DOCUMENT }
```

`Route::native_data` is the screen's data function when that path also has a web page. A phone-only screen that loads a source is a `NativeData` entry instead, and it is not in `routes`. `native_not_found` is the JSON from `404.native.perk`. See [Runtime API](/docs/runtime-api/#compiled-output-types) and [Generated code](/docs/generated-code/#a-native-screen).

The build script also writes every screen to one file, `perk_native/screens.json` in Cargo's `OUT_DIR`. That file is what `perk native` puts in the app, and `App::native_screens()` returns the same text.

### How the two phones agree

The app does not contain code generated from a screen. Each platform has a runtime, written once in Swift and once in Kotlin, that reads the document: it evaluates the expressions, runs the handlers, and draws the tree as SwiftUI or Compose views. `crates/perk-native-spec` is the reference for what a document means. It writes test vectors for expressions, handlers, resolved screens and route matching, and both runtimes must reproduce every one. A screen therefore reads `data.items.length === 0` the same way on the server, on iOS and on Android.

`perk::host_html(DOCUMENT)` draws a document as HTML for a quick look in a browser. It previews the first `{#if}` branch and each `{#each}` body once, and runs nothing. `perk::swiftui` and `perk::compose` print the tree as source text to read. The apps use none of the three.

## What is not there yet

Push notifications, universal links, file uploads, purchases, tablet layouts, offline writes, and Swift or Kotlin of your own beside the screens. Screens ship inside the app, not over the air. Uploading to a store is by hand. See the [roadmap](/docs/roadmap/#phone-apps).
