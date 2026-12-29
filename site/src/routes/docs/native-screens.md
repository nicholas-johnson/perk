---
title: Native screens
description: A .native.perk file is the phone screen for the same route as the web page. perk native builds those screens into an iOS app and an Android app whose widgets are SwiftUI and Jetpack Compose views.
section: Core concepts
order: 207
---

A route can have two views. `src/routes/work/[slug].perk` is the web page: Rust writes its first HTML, and a browser module updates the blocks that read `$state`. `src/routes/work/[slug].native.perk` is the phone screen for that same path. Android, iOS and [macOS](/docs/macos/) share that one screen. The server is not a third design. It hosts the data both clients call, and it compiles the web view.

An unmarked `.perk` file stays a web page. Nothing in an existing app has to change until a screen exists.

This page covers the phone runtime. See [Mac platform limits](/docs/macos/#platform-limits) before sharing mobile integrations with a desktop app. A web page's render function is still ordinary Rust; that is a different use of the word, and the [introduction](/docs/introduction/) uses it that way.

`perk native` builds the screens into a phone app for iOS and for Android. SwiftUI and Jetpack Compose provide the app shell, navigation and built-in controls. The native runtime requires no browser or JavaScript engine. The [phone app tutorial](/tutorials/phone-app/) builds one from an empty directory, and [CLI](/docs/cli/#perk-native) lists the commands.

A native screen can host an [embedded document](#embedded-documents) alongside platform controls. Navigation, lifecycle and the decision to present or dismiss the view remain native.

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

This is the development version of the to-do list from `examples/todos`. It loads one source, keeps one piece of `$state`, and posts to four [actions](/docs/form-actions/).

```perk partial title=src/routes/index.native.perk
<script>
  import { list } from "$sources";
  let draft = $state("");
</script>

<Screen title="Todos">
  <DataSource source={list} load="server" let:data>
    <Row class="add">
      <TextField bind:value={draft} placeholder="What needs doing?" label="New task" />
      <Button class="add" action="/add" reset="draft" fields={{ text: draft }} disabled={draft === ""}>Add</Button>
    </Row>
    <List>
      {#each data.items as item (item.id)}
        <Row class="task">
          <Checkbox value={item.done} action="/toggle" fields={{ id: item.id }} label={item.toggleLabel} />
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

## Shared mobile features

The [0.19 guide](/docs/perk-0-19/) covers revision checks, attachment transfers, typed helpers, local apps and optional device sessions.

See the [offline checklist](/docs/perk-0-19/#build-a-checklist) for local collections, ordered activity, conflict review and private access. The [action reference](/docs/perk-0-18/#device-actions) covers location, calendar, copy, sharing, haptics and custom host actions. Use [text formatting and media](/docs/perk-0-18/#text-and-media) for translations, selectable text, gestures and dynamic playback.

## Services and effects

Use `$native` for a single reply, such as a scan result. Use `<Service>` when the device can keep sending events after a command returns. A service has no visual element. Use `<NativeView>` when the platform also needs to draw a control.

The [Flux pattern](/docs/perk-0-23/#the-flux-pattern) keeps the screen in sync with a device. Send a command with `await $dispatch("Player", { action: "play" })`. Let the service report playback progress through a typed event, assign its value to `$state` and render that value. The player remains the source of truth even when a headset changes the position.

- **Target one service.** The command names a mounted service or its `channel`. Give each instance a distinct channel if you mount several players. A missing or ambiguous target returns `unavailable`.
- **Choose how to handle repeated actions.** Set `delivery="queue"` to preserve order, `delivery="latest"` for a search that supersedes the previous one, or `delivery="drop"` to ignore another tap while a request runs.
- **Respond to changes.** `<Effect watch={track.id} onrun={() => load(track.id)} />` runs when the screen becomes active and when the watched value changes while active. Avoid writing back to the value you watch.

See [service lifetimes and platform code](/docs/perk-0-22/#native-services) and [replay a service event](/docs/perk-0-23/#test-without-a-phone).

## Widgets

The compiler checks each widget and its attributes. Widget names are built in only in `.native.perk` files. Web pages, layouts and components can import components named `Screen`, `Button` or any other widget name. `DataSource` is available on both targets.

| Widget | Attributes | What it is |
| --- | --- | --- |
| `<Screen>` | `title`, `theme`, `class`, `shared`, `messages`, `confirmLeave`, `collection`, `sync`, `syncState`, `live`, `navigationBar`, `tabBar`, `barScheme`, `titleMode`, `onforeground`, `onresume` | The whole screen, once, around everything else. Its children stack from the top. `title` goes in the navigation bar. `onforeground` reports whether this screen is the top of the stack and the app is active. `onresume` fires when that becomes true. |
| `<Stack>` | `class` | Children one under another. |
| `<Row>` | `href`, `class`, `adaptive` | Children side by side. An adaptive row stacks vertically at compact widths or large accessibility text sizes. With `href`, pressing the row opens that screen. |
| `<Text>` | `class`, `format`, `value`, `message`, `selectable`, `animate`, `ontap`, `onlongpress`, `abbreviated`, `zone`, `mode` | Text and `{expressions}`. It holds no widgets. `format="instant"` reads an ISO-8601 `value`. `format="relative"` and `format="stamp"` read Unix seconds or milliseconds. |
| `<Image>` | `src`, `alt`, `class`, `collection`, and with `zoom`: `fallback`, `attempt`, `scale`, `bind:scale`, `onerror`, `onfallback` | A picture from the server, a full URL, a collection handle, or a staged file handle. `src` is required. `alt` is what a screen reader says. Add `zoom` to pinch, pan and double-tap between 1× and 5×. A zoom image fills the remaining screen, so keep it off a scrolling page. `fallback` loads if `src` fails. Change `attempt` to retry. |
| `<List>` | `class`, `scroll`, `onvisible` | A scrolling list with the platform's rows and dividers. Pulling it down loads the screen's data again. `scroll` moves to a row key. `onvisible` reports the first visible row key. |
| `<Scroll>` | `class`, `scroll`, `onvisible`, `onend` | Scrolls its children when they are taller than the screen. `scroll="end"` or `scroll={"end:" + n}` moves to the end. `onend` reports whether the end is on screen. |
| `<Button>` | `onclick`, `href`, `action`, `command`, `refresh` or `profile`, plus `disabled`, `label`, `class`, `delivery` | A press. Use `more` for pagination. `label` is what a screen reader says for a button whose content is a symbol. |
| `<TextField>` | `bind:value`, `value`, `oninput`, `onsubmit`, `record`, `initial`, `error`, `focus`, `onfocus`, `placeholder`, `label`, `kind`, `class` | Use `multiline` and optional `rows` for longer text. `kind` is `text`, `email`, `number`, `password` or `url`: it picks the keyboard, and `password` hides the text. |
| `<Service>` | `name`, `channel`, `identity`, `props`, `events`, `value-*`, `on*`, `delivery` | A subscription to a platform service. Changing `identity` replaces the instance. |
| `<Effect>` | `watch`, `onrun`, `delivery` | Runs a handler on activation and on changes to the watched value. |
| `<Appearance>` | `navigationBar`, `tabBar`, `barScheme`, `titleMode` | Sets [bar appearance](/docs/perk-0-22/#effects-and-presentation) from inside a screen. |
| `<NativeView>` | `name`, `props`, `events`, `value-*`, `on*` | A SwiftUI or Compose view supplied by your app. |
| `<WebView>` | `id`, `policy`, `asset` or `src` | An optional embedded document. |
| `<Preference>` | `key`, `bind:value`, optional `scope` and `action` | Persistent state and background writes. |
| `<FilePicker>` | `label`, `name`, `action`, `collection`, `bind:file`, `stream`, `maxBytes`, `onprogress`, `onstatus`, `onfile` | Pick a file. `action` uploads immediately, `collection` stores it locally, and `bind:file` keeps a screen-scoped handle. |

Keep buttons, file pickers, lists, native views, scrolling containers, text fields and embedded documents outside a `<Button>`. A press has one target.

### Mobile controls

The controls below work on iOS and Android. To run them on either platform, use the local CLI and open **Explore controls** in [Native Controls](https://github.com/nicholas-johnson/perk/tree/main/examples/native-controls). The app includes [a complete screen](https://github.com/nicholas-johnson/perk/blob/main/examples/native-controls/src/routes/catalogue.native.perk), [media controls](https://github.com/nicholas-johnson/perk/blob/main/examples/native-controls/src/routes/media.native.perk) and [specialised examples](https://github.com/nicholas-johnson/perk/blob/main/examples/native-controls/src/routes/views.native.perk).

```sh
cargo run -p perk-cli -- native run ios -p native-controls
cargo run -p perk-cli -- native run android -p native-controls
```

Use `bind:value` for editable values and `bind:open` for presentation. Both connect a writable state variable to the control’s `oninput` event. You can also supply the value and an explicit input handler. For a server-owned checkbox use `value` with `action` and optional `fields`. The server returns the updated state. Bindings keep their types, so changing a stepper gives the app a number.

```perk partial title=order.native.perk
<script>
  let quantity = $state(2);
  let methods = $state(["Pickup", "Post"]);
  let method = $state("Pickup");
  let open = $state(false);
</script>
<Screen title="Order">
  <Stepper label="Quantity" min={1} max={10} step={1} bind:value={quantity} />
  <Picker label="Method" options={methods} bind:value={method} />
  <Button onclick={() => open = true}>Review</Button>
  <Sheet title="Summary" bind:open={open}>
    <Text>{quantity} items by {method}</Text>
  </Sheet>
</Screen>
```

| Controls | Contract |
| --- | --- |
| `Toggle`, `Checkbox` | A boolean, a label and either input handling or a server action. |
| `Picker`, `RadioGroup`, `SegmentedControl` | A string selected from `options`, a nonempty array of distinct strings. |
| `Stepper`, `Slider` | A number between `min` and `max`. The positive `step` defaults to 1. `Slider` sends `oninput` while dragging and `oncommit` when the reader lifts their finger. |
| `DatePicker`, `TimePicker` | Platform pickers display local values. Bind a date as `YYYY-MM-DD` or a time as `HH:mm`. These values carry no time zone. |
| `SearchField` | Text with a label, optional placeholder and `onsubmit`. Use `disabled` or `readonly` to prevent editing. |
| `Progress`, `Spinner` | A fraction from 0 to 1 or an indeterminate wait. Supply a descriptive label. |
| `Chart` | A numeric `values` series with a `label`. `kind` is `bars` (default), `line` or `heat`. Optional `labels` names each point for assistive technology. Set `height` in the widget style. |
| `Canvas` | A `commands` list and a `label`. Each command is `fill`, `linearGradient`, `rect`, `line` or `circle`. Coordinates are fractions of the canvas from 0 to 1. Colours are hex or the named palette. At most 256 commands are drawn. |
| `RichText` | A `value` string with optional `heading`. Uses the same `**bold**` and `*italic*` marks as `<Text format="rich">`. |
| `Alert`, `Confirm` | A title and message with `bind:open`. Handle acceptance with `onconfirm`. A confirmation also supports `oncancel`. |
| `Sheet`, `Dialog`, `Disclosure` | Put content inside the tags. Bind `open` to a boolean. Give a disclosure a label. `ondismiss` fires after a sheet or dialog has closed. |
| `Toast`, `Snackbar` | Bind `open` and provide a short `message`. Keep important information available elsewhere after dismissal. |
| `Menu`, `Toolbar`, `ToolbarItem` | Put buttons inside a labelled menu. Place toolbar items directly inside a toolbar. |
| `Spacer`, `Divider`, `Grid`, `Overlay` | Flexible space, a separator, a grid with 1–64 fixed columns or a minimum column width or layers in source order. |
| `Icon`, `Avatar`, `Badge` | Supply an icon name and label, an image source and alt text, or badge text between tags. |
| `Section`, `SwipeAction` | Group children with an optional title. Add a labelled swipe with `onclick`. Provide a visible button for the same action. |
| `Scroll horizontal`, `Pager`, `Carousel` | Scroll sideways or present a sequence of child views. |
| `PhotoPicker`, `Camera` | Use the file picker contract with `image/*`, including `action`, `collection` or `bind:file`. Camera access starts on a tap. Perk 0.10 captures a preview on Android. Perk 0.11 requests a full-resolution image in a temporary private file. |
| `Video`, `Audio` | Provide a label and a literal HTTPS source. Replace the example's placeholder URLs with your own media. |

Use `onlongpress` on a button for a secondary action. Keep an accessible alternative available. The [Reader example](https://github.com/nicholas-johnson/perk/tree/main/examples/reader) binds its pickers and preferences to the same state so the selected settings survive a restart.

The [Map widget and directions action](/docs/perk-0-19/#maps-and-directions) work independently. `<Chart>` draws a series of numbers. `<Canvas>` draws a bounded list of fill, gradient, rectangle, line and circle commands. `<RichText>` shows a heading with inline emphasis.

### Seek and track audio playback

On iOS and Android, `Audio` shows play and pause controls, elapsed time and a seek slider for recordings with a known duration. Releasing the slider commits the seek. Playback pauses when the app leaves the foreground. After a load or playback error, the listener can retry.

```perk partial title=interview.native.perk
<script>
  let playback = $state("loading");
  let elapsed = $state(0);
  let target = $state(0);
</script>
<Screen>
  <Audio label="Interview" src="https://media.example.invalid/interview.m4a"
    seek={target} onstatus={(s) => playback = s} ontimeupdate={(n) => elapsed = n} />
  <Text>Interview {playback}</Text>
  <Button onclick={() => target = elapsed + 15}>Skip ahead 15 seconds</Button>
</Screen>
```

Replace the example URL with a literal HTTPS URL. The optional `seek` value is an absolute position in nonnegative seconds. The player applies it when the duration becomes available and whenever the value changes, clamping to the end of the recording. Keep the seek target separate from elapsed time so that playback updates do not trigger more seeks.

| Handler | Value |
| --- | --- |
| `onstatus` | `loading`, `ready`, `playing`, `paused`, `ended` or `error` |
| `ontimeupdate` | Position in seconds, approximately twice per second during playback and after seeking or finishing |
| `ondurationchange` | Duration in seconds when known |
| `onprogress` | Fraction played from 0 to 1 when duration is known |
| `onseeked` | Actual position in seconds after a seek completes |
| `onplay`, `onpause`, `onended`, `onerror` | No argument. For example, `onended={() => finished = true}` |

## Offline text and purchases

These features ship in Perk 0.11. Use the local CLI to regenerate both native projects. The server runs Rust. The app owns the download controls, system dialogs and store UI.

### Download a guide

```perk partial title=guide.native.perk
<script>
  let status = $state("idle");
  let progress = $state(0);
</script>
<Screen title="Guide">
  <Download label="Field guide" src="/private/guide" maxBytes="4194304"
    onstatus={(s) => status = s} onprogress={(n) => progress = n} />
  <Text>{status} {Math.round(progress * 100)}%</Text>
</Screen>
```

Register a signed-in text endpoint on your app. Check access to the requested document on every request.

```rust
let app = app.download("/private/guide", |ctx| async move {
    let owner = ctx.require_user()?;
    ctx.guides.read_for(&owner.id).await
});
```

The callback returns `Result<String, perk::Error>`. Perk builds the whole string on each request, computes a strong ETag, answers single byte ranges and sends private, non-cacheable UTF-8 text. For large files use a dedicated endpoint with the same response contract. The widget needs a literal server-relative path, `text/plain`, a strong ETag, an accurate content length and identity encoding. A partial response must include `Content-Range`. A complete replacement starts from byte zero.

A download can use a dynamic local path for an authorized attachment. Use App::download_bytes for binary data. Downloads run while the screen is active. Pause or resume, preview the first 1 MiB offline, or delete the file. The default limit is 64 MiB and the maximum is 256 MiB. Progress is a fraction from 0 to 1. Status values are `idle`, `downloading`, `paused`, `ready` and `failed`. The cache belongs to the server, host and current session. Signing out or rotating the session invalidates access. Applications decide which documents can be retained offline and when they expire.

Try **Offline guide** in the [Native Controls example](https://github.com/nicholas-johnson/perk/tree/main/examples/native-controls). It uses public demo accounts and synthetic text.

### Verify a one-time purchase

```perk partial title=upgrade.native.perk
<script>let status = $state("");</script>
<Screen title="Upgrade">
  <Purchase label="Buy full guide" product="guide.full" action="/verify" onstatus={(s) => status = s} />
  <RestorePurchases label="Restore guide" product="guide.full" action="/verify" onstatus={(s) => status = s} />
  <Text>{status}</Text>
</Screen>
```

This supports a non-consumable product with a matching store identifier. Use a signed-in session and an HTTPS server. Perk includes the store UI and Android billing dependency only for apps with store screens.

```rust
let app = app.purchase("/verify", |ctx, claim| async move {
    let owner = ctx.require_user()?;
    ctx.entitlements.verify_and_grant_once(&owner.id, claim).await
});
```

Here `guides` and `entitlements` are application services. `perk::PurchaseEvidence` carries the store, product, operation and untrusted transaction evidence. Apple supplies a signed transaction and Google Play supplies a purchase token. The app must verify the evidence with the store, check the app and product, enforce ownership, reject revoked transactions and persist the entitlement idempotently. Return `Ok(())` only after the grant is durable. Perk then returns `{"granted":true}` so the native client can finish or acknowledge the purchase. Keep raw evidence out of logs.

Handle `buying`, `restoring`, `pending`, `cancelled`, `empty`, `failed`, `purchased` and `restored`. Offer restore for late approvals and interrupted verification. Read access rights from the server. A status string alone cannot authorise access. Subscriptions, consumable balances, expiration and store submission remain application concerns.

## App-provided native views

Declare the contract in a bundled screen or a reusable native component. For example, a slider can send a number back to the same state it reads.

```html
<script>
  let volume = $state(0.5)
</script>
<Screen title="Volume">
  <Row adaptive>
    <Text>Volume {volume}</Text>
    <NativeView name="Level" props="amount:number" value-amount={volume}
      events="change:number" onchange={(level) => volume = level} />
  </Row>
</Screen>
```

Place the corresponding SwiftUI view in `native/ios/Level.swift` beside your crate's `src` directory.

```swift
import SwiftUI

struct Level: View {
    let input: PerkLevel

    var body: some View {
        Slider(value: Binding(
            get: { input.prop_amount },
            set: { input.on_change($0) }
        ), in: 0...1)
        .accessibilityLabel("Volume")
    }
}
```

Place its Compose implementation in `native/android/Level.kt`.

```kotlin
package dev.perk.ui

import androidx.compose.material3.Slider
import androidx.compose.runtime.Composable

@Composable
internal fun Level(input: PerkLevel) {
    Slider(value = input.prop_amount.toFloat(),
           onValueChange = { input.on_change(it.toDouble()) })
}
```

Run `perk native run ios` or `perk native run android` again after changing the contract or native code. The CLI generates `PerkLevel` and registers the view for the selected target. The same name must have one schema across all screens. Use ASCII letters and digits with an uppercase initial for view names and a lowercase initial for fields. Each declaration accepts up to 64 properties and events in total. Use a comma to separate fields.

| Screen type | Swift | Kotlin |
| --- | --- | --- |
| `string` | `String` | `String` |
| `boolean` | `Bool` | `Boolean` |
| `number` | `Double` | `Double` |

Supply every property. Use expressions for numbers and booleans. A missing or mistyped dynamic value shows a diagnostic in place of the view. Handlers are optional. Emit on the main thread and use finite numbers. Perk discards events from disposed hosts. Keep durable state in the screen or an explicit preference. Use `onDisappear` and `scenePhase` on iOS, or `DisposableEffect` and the activity lifecycle on Android, to stop work and release SDK resources.

By default, an adaptive row stacks for compact horizontal size classes on iOS and below 600 dp on Android. Changing the `medium` breakpoint makes both platforms stack below that width. Accessibility Dynamic Type on iOS or a font scale of 1.5 or higher on Android always stacks the row. Rotation can change the layout while the screen keeps its state. A new process starts fresh except for explicitly persisted values.

The [native-controls example](https://github.com/nicholas-johnson/perk/tree/main/examples/native-controls) asks for one location reading and handles denial. Optional `native/ios/Info.fragment.xml` entries go inside the root Info.plist dictionary. Optional `native/android/Manifest.fragment.xml` elements go before the application element. These files are trusted app source. They apply to the whole target whenever it uses a native extension. Declare only permissions the app needs.

### Support files and typed values

List helper filenames in [native configuration](/docs/configuration/#native). Perk includes each listed file even when the last view using it disappears. Continue to name view implementations after their `NativeView`. A support file alone does not enable a permissions fragment.

```perk partial
<NativeView name="Rating" props="choices:(value:number)[]" value-choices={choices}
  events="pick:(value:number)" onpick={(choice) => rating = choice.value} />
```

`(id:string;enabled:boolean)` describes a flat record of 1–64 scalar fields. Append `[]` to a record or scalar to accept a list. Values must match exactly, including field names, types and finite numbers. Malformed properties show a diagnostic and malformed events are ignored. For this example, Swift receives `[PerkRating_prop_choices]` and Kotlin receives `List<PerkRating_prop_choices>`. Read `choice.field_value` and call `input.on_pick` with a `PerkRating_event_pick`. The screen handler receives `choice.value`.

## Tabs and platform integrations

Use `<Button href="perk:visit/books.example/story/1" confirmLeave={dirty}>Open story</Button>` to visit a screen while preserving the saved home site. Configure at least two exact `link_hosts`. The target must be an allowed host and an existing native screen. When `dirty` is true, the app asks before leaving. The standard leave guard and pending saves still apply. Requests go to the configured server. `perk:host/books.example` saves the site as home. Ordinary HTTPS links open in the browser.


Add optional capabilities under `[native]` in `perk.toml`, then rebuild both apps. A minimal tab setup looks like this.

```toml
[native]
tabs = [{label = "Home", path = "/"}, {label = "Search", path = "/search"}]
```

Each tab keeps its navigation stack. List exact HTTPS hosts in `link_hosts` and publish the platform association files. Configure `auth_start`, `auth_callback` and `auth_finish` together for system browser sign-in. Keep the callback on its own host. Use `push_action` to receive device registration events and `<Button href="perk:notifications">` to ask for permission. The [platform setup guide](https://github.com/nicholas-johnson/perk/blob/main/roadmap/native-delivery.md) covers entitlements, provider setup and callback validation.

Set `installation_id = true` in `[native]` to opt into a random, server-specific installation UUID. Rust handlers can read it with `ctx.installation_id()`. The client controls this optional metadata. Authenticate with the session and authorise the operation separately. Apps that leave the setting off never generate or send this identifier.

## Embedded documents

The native navigation stack presents each document. A view can occupy the whole available screen or share it with native controls. Give it a stable alphanumeric `id`, a literal policy and one source. Keep it outside loops, lists and scrolling containers. Set `WebView { grow: 1; }` to fill the remaining space.

```html
<script>
  let theme = $state("light");
  let phase = $state("");
  let selection = $state("");
</script>
<Screen title="Notes">
  <Button onclick={() => theme = "dark"}>Dark</Button>
  <WebView id="panel" policy="local" asset="panel.html"
    send="theme:string" value-theme={theme}
    receive="selection:string" onselection={(s) => selection = s}
    onstatus={(s) => phase = s} />
  <Text>{phase} {selection}</Text>
</Screen>
<style>WebView { grow: 1; }</style>
```

| Policy | Source | Capabilities |
| --- | --- | --- |
| `local` | `asset="panel.html"` | One self-contained UTF-8 file in the crate's `web/` directory. Inline scripts, styles and data images. No directory access or network resources. |
| `trusted` | `src="https://example.org/embed"` | App-controlled HTTPS page with scripts. Declare messages explicitly. |
| `restricted` | `src="https://example.org/help"` | Read-only document with scripting and messaging disabled. |

The CLI copies only declared files and includes the web runtime only in apps with an embed. Rebuild after changing a document or adding the first view. The iOS implementation requires iOS 18.4 for file picker controls. Android requires a current System WebView for origin-aware messaging and isolation of remote documents. The host rejects redirects and pop-ups. Allow browser links with `external="https://example.org,https://docs.example.org"`. Use a dedicated origin for trusted remote content. Apply a restrictive content security policy there. Never send a credential or an untrusted script through a message.

### Bridge version 1

Declare comma-separated `name:string`, `name:boolean` or `name:number` entries. Each send needs a `value-name` binding and each receive needs an `onname` handler. Native handlers receive text after type validation. Numbers must be finite. The host sends JSON strings through the window message event. The active main document echoes the first ready message within ten seconds.

```js
let instance;
window.addEventListener("message", event => {
  if (event.source && event.source !== window) return;
  let message;
  try { message = JSON.parse(event.data); } catch { return; }
  if (message?.version !== 1) return;
  if (!instance && message.type === "ready") {
    instance = message.instance;
    window.perk.postMessage(JSON.stringify(message));
    return;
  }
  if (!instance || message.instance !== instance) return;
  if (message.type === "theme") document.body.dataset.theme = message.value;
});
function selected(value) {
  if (instance) window.perk.postMessage(JSON.stringify({
    version: 1, instance, type: "selection", value
  }));
}
```

The limits include the whole UTF-8 envelope. Document to host allows 64 KiB and host to document allows 4 MiB. Use `textContent` when displaying text from a message. Validate application data inside any JSON strings separately. A fresh document gets a new instance. The host checks the frame, origin, version, instance, name, size and value before dispatch.

Observe `loading`, `ready`, `failed`, `retry`, `back`, `suspended` and `lost` through `onstatus`. State updates change the bound values in place. For one editor per screen, set `guard="confirm"`. The host sends `back` with a request ID as the value. Reply with `dismiss` and that same value only when the latest changes have been acknowledged. A timeout leaves the document open with options to retry, stay or explicitly discard. Keep recoverable edits as you type.

### Private remote documents

A trusted document can request a separate browser session. Put the launch grant in a native-only server projection. The exchange URL must be a literal HTTPS path on the same origin as the document.

```html
<DataSource source={launch} load="server" let:data>
  <WebView id="workspace" policy="trusted"
    src="https://embed.example.org/document"
    exchange="https://embed.example.org/launch" grant={data.grant} />
</DataSource>
```

1. Authorise the user and the document in the Rust resolver. Issue a short-lived, single-use grant. The native client posts just the `grant` form field to the exchange endpoint. Keep grants out of URLs, page scripts, the bridge and logs.
2. The endpoint consumes the grant atomically and answers with a successful status and a single `__Host-perk-embed` cookie. Require `Secure`, `HttpOnly`, `Path=/`, `SameSite=Strict` or `Lax`, and omit `Domain`. Redirects fail the exchange. Only the isolated document store receives the cookie.
3. Validate the cookie and current document permissions on every request. Check Origin and CSRF on mutations. Authorise any live socket separately. After expiry or a consumed grant, request a new authorised source value before reopening the view.

The optional Rust helper `perk::embed::EmbedSessions` works within one server process. Construct it with the same `SessionStore` passed to `App::session_store`. Use `with_profile_key` for a profile ID stored in the parent session. Define an `EmbedTarget` with trusted origin, site and document identifiers. Call `issue` from the resolver, `exchange` from the dedicated HTTPS POST handler and `identity` from the document handler. Use `revoke` when rights change. Grants last 30 seconds and cookies last five minutes. A multi-worker deployment needs a shared store with atomic consumption.

## Preferences and background saves

```html
<Preference key="font" bind:value={font} />
<Preference key="draft" scope={profile} bind:value={text}
  action="/save" retryable retry={attempt}
  onstatus={(s) => status = s} onsaved={(v) => acknowledged = v} />
```

Bind a string, number or boolean to this invisible control. A restored value uses the type of the initial state. Local values are partitioned by the application, server, session or guest, scope, key and save configuration. Keep credentials in secure session storage. Supply a stable, separate scope for each profile. On a new sign-in the session partition changes. Use a server source to restore account data across devices.

With an action, the phone stores the newest value locally and coalesces writes. It posts `key`, `value`, `scope` and `write_id` as form fields with `Perk-Client: native` and `Perk-Save: 1`. Check authorisation for the key and scope each time. Deduplicate writes on the server using the authenticated account and write ID. Return `Outcome::Success(Redirect::to("/fallback"))` for a successful write. The background client receives a success acknowledgement and stays on the screen. Plain forms and regular native actions keep their redirect behaviour. A background save must preserve the session.

Observe `queued`, `saving`, `saved`, `retrying` or `failed`. The `onsaved` event carries the submitted string. Include a revision when equal values need distinct acknowledgements. Only mark an operation `retryable` when replay is safe. Increment `retry` to request another attempt after failure. Local preferences store small values and pending operations. They do not cache protected pages.

## Search, pagination and uploads

A client source reloads when its arguments change. New searches cancel obsolete work. For pagination, return `items` with stable, nonempty string IDs and a string `next` cursor. Omit the cursor from the template arguments. The runtime supplies it on each subsequent request. An empty or repeated cursor ends paging. Existing rows keep their position when pages overlap.

```html
<List>
  <DataSource source={entries} load="client" args={{ term }} let:data>
    {#each data.items as item (item.id)}
      <Text>{item.title}</Text>
    {/each}
    {#if data.next}<Button more="entries">Load more</Button>{/if}
  </DataSource>
</List>
```

Use a labelled multiline field and post an attachment directly from a platform picker.

```html
<TextField label="Caption" multiline rows="4" bind:value={caption} />
<FilePicker label="Send image" name="photo" action="/upload"
  accept="image/*" maxBytes="1048576" fields={{ caption }}
  onstatus={(s) => status = s} />
```

The row count is 2–20 and defaults to 4. The picker accepts `*/*` by default, with `image/*` as an option. The buffered picker defaults to 1 MiB and accepts up to 16 MiB. Allow for multipart overhead in the server upload limit. Verify the bytes and authorisation in the action before storing a file. The picker reports `cancelled`, `tooLarge`, `uploading`, `failed` or `uploaded`. A failed transfer can be retried without retyping the caption.

### Streaming uploads

```perk partial
<FilePicker stream name="document" action="/import" label="Choose document"
  maxBytes="52428800" onprogress={(p) => progress = p}
  onstatus={(s) => upload = s} />
```

`stream` uses a separate [Rust upload handler](/docs/runtime-api/#app). The client file limit defaults to 1 MiB and can reach 256 MiB. A 50 MiB file needs room for the multipart envelope. For example, set `[server] upload_limit = 53477376` in bytes. This limit applies across the app. Enforce each endpoint’s own file limits while reading.

The picker offers cancellation during transfer. Progress runs from 0 to 1. Wait for `uploaded` to confirm success. An Android provider with no known length may only report completion. Android reads the provider in chunks. iOS stages a temporary multipart file, so allow free disk space for a copy. Re-select the file after a failure or cancellation. The Rust handler owns partial-file cleanup.

### Staged files

Keep a selection on the current screen, preview it, then post the original bytes when the rest of the form is ready.

```perk partial
<script>
  let draft = $state("")
  let stored = $state("")
  async function store() {
    const reply = await $upload("/store", draft, { kind: "cover" }, "id:string")
    stored = reply.status
  }
</script>
<Screen>
  <PhotoPicker label="Choose a cover" name="image" bind:file={draft} accept="image/*" maxBytes="15728640" />
  {#if draft}<Image src={draft} alt="Selected cover" />{/if}
  <Button onclick={store} disabled={draft === ""}>Store cover</Button>
  <Text>{stored}</Text>
</Screen>
```

`bind:file` writes a screen-scoped handle into `$state`. The bytes stay in memory for this screen and identity. Leaving the screen, switching profile or signing out drops them. `<Image src={draft}>` decodes that handle locally. `$upload` posts the file as multipart to an [`App::upload_command`](/docs/runtime-api/#app) path. The picker `name` is the file field. Optional fields are extra text parts. The reply uses the same `status` and `data` envelope as [`$command`](/docs/perk-0-18/). A missing or foreign handle returns `invalid`. Use `collection` when the file must survive navigation or work offline.

## What a screen may contain

A native script can import sources and native components, initialize literal `$state` values and declare [typed action functions](/docs/perk-0-19/#reusable-actions).

The template takes `{expr}`, `{#if}`, `{#each}` and `<DataSource>`, as on the web, in the [template expression language](/docs/expressions/). HTML tags, `{@html}`, `<style global>` and `export const prerender` are rejected. A `<slot>` belongs in `layout.native.perk` or a native component.

### A press and typing

For example, a button press and a field edit can both assign state.

```perk partial
<Button onclick={() => count += 1}>More</Button>
<Button onclick={() => sort = "title"}>By title</Button>
<TextField value={name} oninput={(text) => name = text} />
```

Use `<TextField bind:value={name} />` for the same edit as the last line. The compiler generates the value and input action together. The target must be a single writable state variable, or a non-key field of a keyed `$state` row such as `bind:value={row.placement}` inside `{#each rows as row (row.id)}`. Copy source records into `$state` before editing them. Even with a number keyboard, native text fields emit strings.

A native handler can assign one or more `$state` variables. Each assignment uses `=`, `+=`, `-=`, `*=` or `/=` with a template expression on the right, or `++` or `--`. Use a block to update related values in order, as in `onclick={() => { city = ""; postcode = "" }}`. Perk publishes one update after the block. A handler can also invoke a named native function. Other JavaScript calls are rejected. On the web, handlers stay arbitrary JavaScript and stay in the browser.

A `<Button>` accepts a single operation. In addition to `onclick`, you can use the following attributes.

- `more="entries"` requests the next page of an enclosing client source.
- `href="/work/{item.slug}"` opens a screen. A path that has no screen, and a full URL, open in the phone's browser.
- `action="/add"` posts to that [action](/docs/form-actions/), with `fields` as the form's fields: `fields={{ id: item.id, text: draft }}`.

Form posts share a screen-wide busy state. A successful post preserves drafts by default. Use `reset="draft"` to reset that input if its value and editor are unchanged. Named actions allow independent writes per row.

### Responsive layouts

Use one native screen for a phone, a tablet or a resized window. The read-only `viewport.width` is the available width in whole points on iOS and dp on Android. Exactly one width category is true. The defaults are `viewport.compact` below 600, `viewport.medium` from 600 to 839 and `viewport.expanded` from 840 upwards.

Override the thresholds in [`[native.breakpoints]` in perk.toml](/docs/configuration/#native-breakpoints) and rebuild the app. The same values control viewport expressions, style blocks and split views.

```html
<script>
  let reading = $state(false);
</script>
<Screen title="Library">
  <SplitView bind:open={reading}>
    <Sidebar>
      <Button onclick={() => reading = true}>Open reading list</Button>
    </Sidebar>
    <Detail>
      {#if viewport.expanded}<Text>Reading list</Text>{/if}
      <Grid minColumnWidth={180}>
        <Text>Treasure Island</Text>
        <Text>Persuasion</Text>
        <Text>Little Women</Text>
      </Grid>
    </Detail>
  </SplitView>
</Screen>
<style>
  Screen { padding: 16; max-width: 1200; }
  Grid { gap: 12; }
  @medium { Screen { padding: 24; } }
  @expanded { Screen { padding: 32; } }
</style>
```

Put `SplitView` directly inside `Screen`, with `Sidebar` followed by `Detail`. At the medium breakpoint and above, both panes appear. Compact windows show the sidebar until `open` becomes true. Back sends `false` to `oninput`. Use `bind:open` for a boolean or supply `open` and `oninput` yourself. Screen state survives resizing. Give each pane its own `Scroll` for long content. See the [reading list example](https://github.com/nicholas-johnson/perk/blob/main/examples/native-controls/src/routes/library.native.perk).

Choose `minColumnWidth` for as many columns as fit inside the grid after gaps, or `columns` for a fixed count. A narrow grid can always shrink to one column. Accessibility Dynamic Type or Android font scale of 1.5 and above selects one column and one pane.

Style blocks are cumulative. `@medium` applies to medium and expanded windows. `@expanded` applies only to expanded windows. The usual class precedence and source order apply. `max-width` on `Screen` centres the content and includes padding. The width categories still follow the window.

### Style

`<style>` is not CSS. A selector is one widget, or a widget and a class (`Text.title`). Each declaration is `name: value;`. Sizes are plain numbers: points on iOS, density-independent pixels on Android.

| Property | Values |
| --- | --- |
| `padding` | One number for every side, two for top and bottom then left and right, or four for top, right, bottom, left |
| `gap` | The space between a container's children |
| `width`, `max-width`, `height`, `radius` | A number |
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

### Named themes

Use `<Screen theme={theme}>` to select a [configured theme](/docs/configuration/#native) by name. A switch updates built-in widgets and custom views in place. SwiftUI controls read `@Environment(\.perkTheme)` and use `theme.font("body")` or `theme.color("accent")`. Compose controls read `MaterialTheme.typography`, `MaterialTheme.colorScheme` and `LocalPerkColors.current`. Check light and dark palettes, contrast and large system text on both platforms.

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

### Independent and dependent reads

A native component gets its own local `$state` at every call site. Inside an `{#each}`, give the row a stable key such as `(item.id)`. Reordering a row or refreshing its data preserves its draft. Removing it discards its local state and detaches its outstanding reads. Reinserting that key starts a new editor. Duplicate keys are reported on screen. Leave state in the parent only when it really is shared.

Two client loads can use one resolver with different arguments. Equivalent initial reads on one screen can share a request. Status, retry, refresh, pagination and command invalidation belong to each instance. A button inside a source can still use its name. Give siblings distinct aliases when a button outside their bodies needs to choose.

```perk partial
<DataSource source={chapter} as="left" load="client" args={{ id: "A" }} let:a>
  <Text>{a.title}</Text>
</DataSource>
<DataSource source={chapter} as="right" load="client" args={{ id: "B" }} let:b>
  <Text>{b.title}</Text>
</DataSource>
<Button refresh="right">Refresh B</Button>
```

The alias is local to the screen. The server still sees `__only=chapter` and returns `s.chapter`. Each resolver has one projection per route that includes fields needed by all its uses. Distinct arguments require client loads. The initial server batch still loads each resolver once.

```perk partial
<DataSource source={book} load="server" let:story>
  {#if story.featuredChapterId}
    <DataSource source={chapter} load="client" let:item
      args={{ id: story.featuredChapterId }}
      poll={muted ? null : item.closed ? 30 : item.live ? 3 : 8}>
      <Text>{item.title}</Text>
    </DataSource>
  {/if}
</DataSource>
```

Declare `muted` as boolean state. The child starts only when the ID is present. A different ID detaches the old request. A response for the old ID cannot replace the new result. Fields read only in an argument, a timer or an assignment count towards the projection. Loading once per distinct row argument can be expensive. Prefer a batched resolver for long lists.

Polling accepts a literal or an expression. An interval is 1–86400 whole seconds. `null` pauses the timer without suppressing the initial load. The result is initially unavailable, so provide a fallback such as `8`. Changing the interval replaces the timer. Resuming after a pause asks for a fresh result. A timer skips ticks while its request is pending. Keep writes such as renewing a lease in a separate command.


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

## Profiles, commands and refresh

For an account with multiple profiles, first use an authorised server action to select a profile and store its ID with `ctx.insert("active", id)?`. On a confirmation screen, use `<Button profile={data.id}>Use profile</Button>`. The button sets the client’s expectation for this run, clears private screens and drafts across tabs, and returns to the first root. An empty string clears the selection. Use 1–128 ASCII letters, digits, dots, underscores or hyphens. Select again after relaunch.

Clients send `Perk-Expected-Profile` and discard late responses across profile changes, including a switch from A to B and back to A under the same sign-in token. Call `ctx.require_profile("active")?` in each protected resolver, command, action or upload. Check resource ownership separately and enforce permissions at commit time. A client-supplied ID alone grants no rights.

```perk partial
<DataSource source={balance} load="client" status="state" hideStale poll="60" let:data>
  <TextField label="Note" record={data.id} initial={data.note} bind:value={note}
    error={result.errors?.note} focus={result.status === "invalid"}
    onfocus={(active) => focused = active} />
  <Button command="/spend" result="result" invalidate="balance"
    fields={{ operation, note }}
    disabled={state !== "fresh" || data.credits === 0 || result.status === "pending" || result.status === "unknown"}>
    Spend one credit
  </Button>
</DataSource>
<Button refresh="balance">Refresh balance</Button>
```

Declare `state`, `note`, `focused`, `operation` and `result` as writable `$state` variables. Start `result` with `{ status: "idle" }`. Use a stable, nonempty `record` key. The field takes its initial text once for that record, keeps edits on refresh and resets when the key changes. `onfocus` receives a boolean. `focus` requests focus and `error` displays the server’s field message.

`command` posts JSON to a local `App::command` endpoint. `result` names the state that receives the response. Ordinary `action` buttons still submit forms and follow redirects. Custom views can use `ScreenSession.command` for the same request and response handling.

| Status | Meaning |
| --- | --- |
| `submitting` | The request is in flight. |
| `success` | Return `{"status":"success","data":{...}}`. Perk refreshes the named `invalidate` source. |
| `invalid` | Read `result.errors` by field name. HTTP 400 or 422 with `errors` also selects this status. |
| `conflict` | The server reports a conflict, including HTTP 409. Keep the draft for review. |
| `pending` | The server is still processing the operation, including HTTP 202. |
| `unknown` | A lost reply, invalid success envelope, timeout or server error leaves the outcome uncertain. |
| `failed` | The server rejected the request or the client could not prepare it. |

Choose and persist a unique operation ID before a spend. Keep another spend disabled while the outcome is pending or unknown. Offer a separate `command="/receipt"` with the same ID and profile. Store a durable receipt atomically with the debit, deduplicate on the server, and check the balance at commit. The [native-controls example](https://github.com/nicholas-johnson/perk/tree/main/examples/native-controls) uses a single synthetic operation per profile with in-memory receipts.

`refresh` and `invalidate` name a source on this screen. `status` tracks `loading`, `fresh`, `stale` during a refresh with visible cached data, or `failed`. `hideStale` removes the source’s contents during refresh and after failure, keeping the spend button unavailable until a fresh balance arrives. `poll` takes a [literal or expression](#independent-and-dependent-reads) in seconds and pauses when the screen is covered or the app is in the background.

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
| The user goes back, or returns to the app | Keeps state and loaded pages. Pull to refresh restarts pagination. |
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

Screens ship inside the app. Applications own entitlement and offline retention policies and store submission. See the [roadmap](/docs/roadmap/#phone-apps).
