---
title: What’s new in Perk 0.22
description: Subscribe to device services and dispatch ordered commands on iOS and Android.
section: Start here
order: 104
---

See [the Flux pattern in Perk 0.23](/docs/perk-0-23/) for a player example with an offline replay scenario.

## Native services

Use a service when the device can publish changes after an action returns. A player might report progress or an interruption. The screen renders the latest state.

```perk partial title=player.native.perk
<script>
  let position = $state(0)
  async function play() {
    await $dispatch("Player", { action: "play" })
  }
</script>
<Screen title="Player">
  <Service name="Player" props="track:string" value-track="intro"
    events="progress:number" onprogress={(value) => position = value} />
  <Text>{position}</Text>
  <Button delivery="queue" onclick={() => play()}>Play</Button>
</Screen>
```

Supply `native/ios/Player.swift` and `native/android/Player.kt`. Perk generates the typed input and registers the service only for projects that declare it. Use the same property and event schemas as a native view. A service occupies no layout space.

```swift
import PerkCore

final class Player: NativeService<PerkPlayer> {
    override func update(_ old: PerkPlayer?, wasActive: Bool) {
        if old?.prop_track != input.prop_track { input.on_progress(0) }
    }
    override func dispatch(_ command: JSON) async -> JSON {
        // Call the player here and return its outcome.
        return .outcome("unavailable")
    }
}
```

```kotlin
package dev.perk.ui

import dev.perk.core.*

internal class Player : NativeService<PerkPlayer>() {
    override fun update(old: PerkPlayer?, wasActive: Boolean) {
        if (old?.prop_track != input.prop_track) input.on_progress(0.0)
    }
    override suspend fun dispatch(command: Json): Json = outcome("unavailable")
}
```

The first update has no previous input. A changed property refreshes the same instance. Set `identity={track.id}` to replace the instance when a different track opens. A keyed row keeps its service on reorder. Keep the row ID stable and update its other fields.

Check `foreground` in the update callback. Use `task` to run cancellable work and override `dispose` to stop external listeners. Removing the declaration, leaving the screen or replacing the session closes the binding. For shared backing objects use `session.screenServices`, `app.profileServices` or `app.applicationServices`. The first two stores are cleared when their owning screen deactivates or profile changes respectively. Keep private data out of the application store.

## Commands

A service can dispatch events with a typed scalar, record or list. Send a command to a mounted service with `await $dispatch("Player", { action: "play" })`. To check a successful response, pass a third argument such as `"elapsed:number"`. Each target must resolve to exactly one mounted service. Set a unique `channel` on each declaration when sharing a service type across targets.

Use `delivery="queue"` for commands that must run in order, `"latest"` for cancellable searches and `"drop"` to ignore duplicate in-flight submissions. Async events on WebView, Service and Effect use a queue by default. All message types on a single WebView share its queue. For large documents, send chunks to the service, echo the assembled proof back to the document and persist only after the document acknowledges the complete transfer. Discard partial transfers on disposal.

For a single result, keep using `$native`. Register a function in `app.sessionActions` to receive the originating session alongside the payload. The Android host exposes `app.activity` and `app.launchResult`. On iOS use `session.presenter` or a service’s `pickDocument`.

## Effects and presentation

`<Effect watch={batch.id} onrun={() => acknowledge(batch.id)} />` runs on activation and when the watched value changes while visible. The next activation uses the latest value. Use `ondismiss` on a sheet or dialog for navigation that depends on dismissal.

Set `navigationBar` and `tabBar` to `hidden` or `visible` on Screen, or use a nested `Appearance` declaration. Use `barScheme` for light or dark bars and `titleMode="inline"` for the compact iOS title.

In native replay each snapshot lists live subscriptions under `services`. Send a synthetic event with `{"service":"Player","event":"progress","value":"42"}`. Supply synthetic action results for device operations. Replay never opens hardware.

## Canvas and RichText

`<Canvas commands={marks} label="Progress" />` draws up to 256 `fill`, `linearGradient`, `rect`, `line` and `circle` commands. Coordinates are fractions from 0 to 1. Colours are hex or a named palette colour.

`<RichText heading="Weekend walk" value="Start at the **museum**." />` shows an optional heading and the same inline emphasis as `<Text format="rich">`.

## Screen, sheet and list events

`<Screen onforeground={(visible) => showing = visible} onresume={() => reload()}>` reports when the screen is the top of the stack and the app is active. `<Sheet ondismiss={() => leave()}>` fires after the sheet has closed. `<List scroll={id} onvisible={(key) => first = key}>` and `<Scroll scroll="end" onend={(atEnd) => more = !atEnd}>` move to a row or the end and report what is on screen.

`<Slider label="Position" value={preview} min={0} max={100} oninput={(value) => preview = value} oncommit={(value) => saved = value}>` separates the drag from the release.

`await $refresh("entries")` returns when that source has finished loading. `await $refresh("")` waits for every source on the screen.

`<Text format="instant" value={opening} abbreviated zone />` formats an ISO-8601 instant in the device zone. `<Text format="stamp" value={date} mode="detail" />` shows the time for today and includes the date for older entries. `<Text format="relative" value={date} />` uses a relative phrase.

`bind:value={row.placement}` writes a non-key field of a keyed `$state` row.

`await $calendar({ title, start, end, url, notes, alarm: 15 })` can pass an event link and notes. The reminder in minutes applies to iOS and to the Android calendar export. `start` and `end` may be Unix milliseconds or ISO-8601 strings. `minutes` can replace `end`. Android offers to share a calendar entry if no calendar app can insert the event.

Styles accept `opacity` from 0 to 1, and a linear gradient from `background` to `background-end` with optional `gradient` direction.
