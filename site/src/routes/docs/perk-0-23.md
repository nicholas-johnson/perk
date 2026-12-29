---
title: What’s new in Perk 0.23
description: Follow a play button through the Flux pattern and replay a native service event without a phone.
section: Start here
order: 102
---

Perk 0.23 adds a worked example of the **Flux pattern** on iOS and Android and expands the [native screen reference](/docs/native-screens/#widgets). The example uses the [services and commands introduced in 0.22](/docs/perk-0-22/). The compiler and runtime APIs are unchanged.

## The Flux pattern

Tapping **Play** tells you what the listener wants. Only the player knows how far the track has advanced. Keeping those two facts separate lets a button, a headset and a playback interruption all update the same display.

Flux keeps data moving in one direction. The view sends an action, a dispatcher routes it to a store, and the view renders the resulting state. In this example, `$dispatch` routes a command to one service. The player owns playback and the screen keeps the latest reported position in `$state`. You can use this pattern without a global store or a separate Flux library.

Save this screen as `src/routes/player.native.perk` in a Perk app.

```perk partial title=src/routes/player.native.perk
<script>
  let seconds = $state(0)
  let failed = $state(false)

  async function play() {
    const result = await $dispatch("Player", { action: "play" })
    failed = result.status !== "success"
  }
</script>

<Screen title="Player">
  <Service name="Player" props="track:string" value-track="intro"
    events="progress:number" onprogress={(value) => seconds = value} />
  <Text>{seconds} seconds</Text>
  <Button delivery="drop" onclick={() => play()}>Play</Button>
  {#if failed}<Text>Couldn’t start playback. Try again.</Text>{/if}
</Screen>
```

1. **Action.** A tap calls `play()`. The button ignores duplicate taps while its handler is running.
2. **Command.** `$dispatch` sends the request to the mounted `Player` service. The result determines whether to show an error. A successful request leaves the counter where it is.
3. **Event.** The service emits `progress` as the track advances. Only `onprogress` writes `seconds`.
4. **View.** The text reads `seconds`. If the listener seeks with a headset, the same event updates the text without another tap.

For a device build, supply `native/ios/Player.swift` and `native/android/Player.kt`. The [service guide](/docs/perk-0-22/#native-services) shows how to connect the platform callbacks and stop listening when the screen closes.

## Test without a phone

You can test the screen before implementing the player. Save this scenario as `player.json` in the app directory. The first assertion catches a screen that advances the counter as soon as the command succeeds. The last one checks that a failed request keeps the last known position.

```json title=player.json
{
  "steps": [
    {"event":"click", "label":"Play", "result":{"status":"success"}},
    {"expect":{"state":{"seconds":0, "failed":false}}},
    {"service":"Player", "event":"progress", "value":"42"},
    {"expect":{"state":{"seconds":42, "failed":false}}},
    {"event":"click", "label":"Play", "result":{"status":"unavailable"}},
    {"expect":{"state":{"seconds":42, "failed":true}}}
  ]
}
```

```sh
perk native replay /player player.json --json
```

Look for `"seconds": 42` in the trace’s `changed` field. Replay supplies the command results and events. Test actual playback, interruptions and headset controls on a device.

## Upgrade from 0.22

```sh
cargo install perk-cli --version '=0.23.0' --locked
```

Set `perk` and `perk-compiler` to `"0.23"` in `Cargo.toml`. Update any direct dependencies on `perk-config`, `perk-markdown` and `perk-test` to the same line. Run `cargo check` and `perk check`, then commit the updated lockfile. Existing 0.22 screens need no edits. Rebuild the server, browser assets and native apps together using the [upgrade guide](/docs/compatibility/).
