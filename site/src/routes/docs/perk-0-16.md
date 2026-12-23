---
title: What’s new in Perk 0.16
description: Share native controls and themes, keep edits across refreshes and handle profile changes and large uploads on iOS and Android.
section: Start here
order: 104
---

## Upgrade from 0.15

```sh
cargo install perk-cli --version 0.16.0 --locked
```

Set `perk` and `perk-compiler` to `"0.16"` in Cargo.toml. Keep existing features and update any direct dependencies on `perk-config`, `perk-markdown` and `perk-test` to the same line. Run `cargo check`, review the lockfile, then run `perk check` and `cargo test --locked`. Regenerate your native projects and rebuild both apps.

Existing TOML files, scalar controls, form posts and redirects still work. If you construct `perk_config::NativeConfig` in Rust, add `ios_support`, `android_support` and `themes` or use `..Default::default()`. Compiler integrations that match `perk_compiler::NativeType` should handle `Record` and `List` and borrow or clone values that previously implemented `Copy`.

## Share a control between screens

The [credit demo](https://github.com/nicholas-johnson/perk/tree/v0.16.0/examples/native-controls#credit-demo) uses a rating control. It receives a list of choices and sends the selected record back to the screen.

```perk partial
<NativeView name="Rating" props="choices:(value:number)[]" value-choices={choices}
  events="pick:(value:number)" onpick={(choice) => rating = choice.value} />
```

Perk generates [typed properties and events](/docs/native-screens/#support-files-and-typed-values) for SwiftUI and Compose. List shared helpers separately in `[native]` under `ios_support` and `android_support`. Removing the last use of a view leaves those helpers available to the rest of the app.

Switch [named themes](/docs/native-screens/#named-themes) with `<Screen theme={theme}>`. Light and dark palettes, system font families and scalable sizes apply to built-in widgets and custom views.

## Keep edits and private data separate

A bound `TextField` takes `initial` once per `record`. Refreshing the same record keeps the draft. Use `error`, `focus` and `onfocus` to guide corrections. One handler can update related state variables together.

When two profiles share a sign-in token, select the authorised profile on the server, then use `Button profile` on the client to clear private screens and discard late responses. Call `ctx.require_profile("active")?` on protected requests if `active` is your session key. The app still checks resource permissions. Plan the [rollout](/docs/compatibility/) for installed clients that do not yet send the expected profile.

## Check a receipt before retrying

A [JSON command](/docs/native-screens/#profiles-commands-and-refresh) can return saved data, field errors, a conflict or a pending result. A lost reply produces an unknown outcome. Use the original operation ID to check a receipt. The demo uses one synthetic credit per profile. Production apps must store receipts durably and deduplicate writes.

Refresh the balance by name or set `invalidate="balance"` on a successful command. `hideStale` keeps the old balance and spend button off screen until the balance is verified. Optional polling pauses when a screen is covered or the app is in the background.

## Visit another site or upload a document

Use [`perk:visit/host/path`](/docs/native-screens/#tabs-and-platform-integrations) to open an allowed site and route without changing the saved home. Use `confirmLeave={dirty}` to check for unsaved edits.

Pair [`FilePicker stream`](/docs/native-screens/#streaming-uploads) with `App::stream_upload` to send large documents with progress and cancellation. The demo allows 50 MiB per file and 51 MiB per request. The buffered picker keeps its 16 MiB maximum.
