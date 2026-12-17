---
title: What’s new in Perk 0.9
description: Upgrade from 0.8 and try Perk Test, responsive images, persistent layouts and custom native views.
section: Start here
order: 105
---

Perk 0.9 adds an editor language server and a browser test runner. It also lets you keep a layout alive across visits, render responsive images without JavaScript and put your own SwiftUI or Compose views inside a native screen. The deployed server runs compiled Rust.

## Upgrade from 0.8

Install the matching CLI and check the executable on your path.

```bash
cargo install perk-cli --version "0.9" --locked
perk --version
```

Change the Perk entries in your app’s `Cargo.toml`. Keep your existing features and other dependencies.

```toml
[dependencies]
perk = "0.9"

[build-dependencies]
perk-compiler = "0.9"
```

Run `cargo check`, `perk check` and `cargo test`. Commit the updated lockfile. Rebuild native apps to ship new screen definitions. If you are upgrading from 0.7, start with the [0.8 migration notes](/docs/perk-0-8/).

### Changes to check

- **Logical expressions.** `&&` and `||` now return the selected operand across Rust, JavaScript, Swift and Kotlin. For example, `0 && "ready"` displays `0`. Use `!!(a && b)` when you need a boolean or a conditional block to hide the result. See [logical operators](/docs/expressions/#logical-operators).
- **Rust struct literals.** Add `endpoints: vec![]` to hand-written `Manifest` values and `service_worker: false` to exhaustive `BuildConfig` literals. Generated manifests and default configuration already include them.
- **Navigation.** Personalised persistent regions need a public, opaque identity label. Call `clearNavigation()` after successful sign-out. Never expose a session token as a layout key.

## Test an existing page

[Perk Test](/docs/testing/#running-page-tests) runs YAML scenarios against your compiled app in Chromium. Install Node.js 22 or newer and npm on the development machine or CI runner. In an existing app without browser tests, run these commands.

```bash
perk test init
perk test install
perk test --coverage
```

Use [`perk lsp --stdio`](/docs/cli/#perk-lsp) for completion and go-to-definition, `perk check --json` for structured diagnostics and `perk types` for projected TypeScript declarations. Start a project with `perk new journal --template blog` or `perk new team --template dashboard`.

## Web and native features

| Goal | What to use |
| --- | --- |
| Update a single row | [Reactive blocks](/docs/template-syntax/) can read the row Rust rendered. Conditional spreads, component choices, exit transitions and browser promises are supported. |
| Send smaller images | [Imported assets](/docs/project-structure/#imported-assets) generate hashed URLs and optional AVIF, WebP and fallback candidates. |
| Show fast sections first | Experimental [parallel streaming](/docs/server-loading/#parallel-streaming) sends sections as they finish. With scripts disabled the results appear after the shell in arrival order. |
| Keep an edited field across visits | [Persistent layouts and history](/docs/pages-and-routes/#persistent-layouts-and-history) support shallow navigation, focus restoration and snapshots. |
| Call Rust | Use [nested source arguments](/docs/data-sources/#structured-arguments) or [colocated endpoints](/docs/runtime-api/#colocated-endpoints) for fixed HTTP paths. |
| Cache assets offline | [Optional asset caching](/docs/deployment/#optional-asset-caching) verifies versioned assets and excludes HTML and application data. |
| Integrate a platform SDK | [Native views](/docs/native-screens/#app-provided-native-views) expose typed properties and callbacks. Adaptive rows respond to width and text size. |
