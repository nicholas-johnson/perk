---
title: What’s new in Perk 0.13
description: Upgrade from 0.12 and add seeking, progress and playback events to native audio on iOS and Android.
section: Start here
order: 104
---

## Upgrade from 0.12

See [compatibility and upgrades](/docs/compatibility/) for the migration checklist and server rollback procedure. Install the matching CLI.

```sh
cargo install perk-cli --version 0.13.0 --locked
```

Set `perk` and `perk-compiler` to `"0.13"` in Cargo.toml. Keep your existing features. If your Rust tools depend directly on `perk-test`, use `"0.13"` there too. Run `cargo check`, `perk check` and `cargo test`, then regenerate and rebuild your native apps.

Existing `Audio` widgets pick up the new controls without markup changes. On iOS and Android, listeners can play, pause, retry after a failure and drag a slider when the duration is known. Playback pauses when the app leaves the foreground.

## Respond to playback

Give a lesson a shortcut to the first exercise and reveal a review prompt when the recording ends.

```perk partial title=audio.native.perk
<script>
  let target = $state(0);
  let finished = $state(false);
</script>
<Screen title="Listening practice">
  <Audio label="Lesson one" src="https://media.example.invalid/lesson.m4a"
    seek={target} onplay={() => finished = false} onended={() => finished = true} />
  <Button onclick={() => target = 30}>Jump to the exercise</Button>
  {#if finished}
    <Text>Which three words did you hear?</Text>
  {/if}
</Screen>
```

Replace the placeholder with a literal HTTPS URL for your recording. The player seeks when the target changes. The value is an absolute time in seconds, so setting it to 30 again has no effect until it changes to another value.

Use `ontimeupdate` to follow elapsed seconds and `onseeked` to read the position the player reached. For a progress bar, `onprogress` supplies a fraction between 0 and 1. See the [complete event reference](/docs/native-screens/#seek-and-track-audio-playback) and the [15-second skip example](https://github.com/nicholas-johnson/perk/blob/v0.13.0/examples/native-controls/src/routes/media.native.perk).
