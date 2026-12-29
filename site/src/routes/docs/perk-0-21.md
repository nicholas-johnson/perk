---
title: What’s new in Perk 0.21
description: Draw charts, zoom in on images and preview files before uploading them on iOS and Android.
section: Start here
order: 103
---

Native screens can now plot a series of numbers, let readers zoom in on a cover and show a preview before they upload a new one.

## Chart

`<Chart>` draws a numeric `values` series. `kind` is `bars` (the default), `line` or `heat`. Give it a `label`. Use the optional `labels` list to name each point for assistive technology. Set `height` in the widget style.

```perk partial title=weekend.native.perk
<script>
  let distances = $state([3, 5]);
  let days = $state(["Saturday", "Sunday"]);
</script>
<Screen title="Weekend">
  <Chart values={distances} labels={days} label="Distance in kilometres" />
</Screen>
```

The runtime keeps `values` as numbers. At most 366 points are drawn.

For `Canvas`, `RichText` and screen events, see [Perk 0.22](/docs/perk-0-22/#canvas-and-richtext).

## Image zoom

Default `<Image>` is unchanged: a fitted picture with no gestures, so a thumbnail in a scrolling list does not steal the drag.

Add `zoom` on a dedicated screen. The screen fills the viewport so the picture has a bounded stage. Pinch scales between 1× and 5×. Pan stays inside the fitted overflow. Double-tap toggles 1× and 2.5×. Changing the view size or `src` resets zoom and pan.

```perk partial title=cover.native.perk
<script>
  let scale = $state(1);
  let failed = $state(false);
  let preview = $state(false);
  let attempt = $state(0);
</script>
<Screen title="Cover">
  {#if failed}
    <Text>Couldn’t load this cover.</Text>
    <Button onclick={() => { failed = false; attempt += 1 }}>Retry</Button>
  {:else}
    <Image class="stage" src="/cover.webp" fallback="/cover-small.webp" alt="Book cover" zoom
      attempt={attempt} bind:scale={scale}
      onerror={() => failed = true} onfallback={() => preview = true} />
    <Button onclick={() => scale = scale > 1 ? 1 : 2.5}>{scale > 1 ? "Fit" : "Zoom in"}</Button>
    {#if preview}<Text>Showing the smaller cover.</Text>{/if}
  {/if}
</Screen>
<style>
  Image.stage { grow: 1; }
</style>
```

`fallback` is tried only after `src` fails. `onfallback` fires when that smaller picture is shown. `onerror` fires when both loads fail. `attempt` reloads the same URLs. `bind:scale` keeps a Zoom in / Fit button in the template.

`zoom` cannot be combined with `collection`. Gallery plates and list covers should keep the default image.

## Staged files

Add `bind:file={draft}` to a `PhotoPicker`, `Camera` or `FilePicker` to keep the selection on the current screen. For a photo, use `<Image src={draft} />` to show a local preview. When the user submits the form, call `$upload` to send the file and any extra fields to a Rust `App::upload_command` handler.

See the [staged file example](/docs/native-screens/#staged-files) for the complete picker and submit button.

## Upgrade from 0.20

```sh
cargo install perk-cli --version '=0.21.0' --locked
```

Set your Perk dependencies to `0.21`, update the lockfile and run `perk check`. Rebuild the server and browser assets together. Regenerate and rebuild native apps to pick up the SwiftUI and Compose changes. Existing `<Image>` tags keep their current behaviour. See [compatibility and upgrades](/docs/compatibility/).
