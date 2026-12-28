---
title: What’s new in Perk 0.22
description: Subscribe to device services and dispatch ordered commands on iOS and Android.
section: Start here
order: 104
---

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
