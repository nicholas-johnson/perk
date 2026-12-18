---
title: What’s new in Perk 0.11
description: Upgrade from 0.10 and try route guards, persistent layouts, responsive native screens and the macOS preview.
section: Start here
order: 105
---

## Upgrade from 0.10

Install the matching CLI.

```sh
cargo install perk-cli --version 0.11.0 --locked
```

Set both `perk` and `perk-compiler` to `"0.11"` in Cargo.toml. Keep your existing features. Run `cargo check`, `perk check` and `cargo test`, then regenerate and rebuild any native projects. The independent `perk-test` crate stays at 0.1.0.

## Share request state

Pass a viewer from Axum middleware to Perk with [typed request extensions](/docs/runtime-api/#typed-request-extensions). Use [route guards](/docs/runtime-api/#route-guards-and-middleware) to check access before loading data for pages, refreshes and native requests.

## Keep a player running

Register a player with `onLayoutMount` in a [shared layout](/docs/pages-and-routes/#persistent-layouts-and-history). It can keep playing as readers move between chapters. Return a cleanup function to release it when they leave the layout.

## Adapt native screens

Use [responsive layouts](/docs/native-screens/#responsive-layouts) to show a list and its detail side by side when the window has room. Try [offline text and one-time purchases](/docs/native-screens/#offline-text-and-purchases) in the native controls example. Physical device, tablet and store testing remain open.

On macOS 14 or later with the matching developer tools, try the debug preview from the repository root.

```sh
cargo run -p perk-cli -- native run macos -p hello
```

The [macOS preview](/docs/cli/) supports local debug runs. Camera capture, purchases, embedded web content and custom native views remain mobile-only in this preview.
