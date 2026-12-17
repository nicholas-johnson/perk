---
title: What’s new in Perk 0.8
description: Upgrade from 0.7 and try streaming HTML, route groups, typed operations and native WebViews.
section: Start here
order: 106
---

Perk 0.8 lets a Rust server send the useful part of a page while a slower section loads. On phones, SwiftUI and Jetpack Compose can present a web document inside a native screen. You can adopt these features independently.

## Upgrade from 0.7

Install the 0.8 CLI and check which version your shell finds.

```bash
cargo install perk-cli --version "0.8" --locked
perk --version
```

For a new project, run `perk new my-app`, then `cd my-app` and `perk dev`. For an existing project, change the two version requirements in `Cargo.toml`. Keep your existing feature flags and other dependencies.

```toml title=Cargo.toml
[dependencies]
perk = "0.8"

[build-dependencies]
perk-compiler = "0.8"
```

From your app directory, compile the templates, rebuild the Rust binary and run your tests. Review the changes to `Cargo.lock` before committing them.

```bash
perk check
cargo build
cargo test
perk routes
```

Use `perk routes` to compare the JavaScript and CSS sizes of the routes you changed. If you ship a phone app, rebuild it to include new native screens and bundled documents. Test the existing app against the updated server before changing the [minimum supported app version](/docs/native-screens/#turning-old-apps-away).

## Choose what to try first

| If you want to… | Start here |
| --- | --- |
| Show an article while comments load | Use [ordered HTML streaming](/docs/server-loading/#ordered-html-streaming) for the comments. Rust sends both sections in one response, even with browser scripts disabled. |
| Share a layout without changing public URLs | Put related pages in a [route group](/docs/pages-and-routes/#route-groups-and-layout-resets). Reset the layout for a full-screen page. |
| Warn before leaving an unsaved draft | Enable [client navigation](/docs/pages-and-routes/#client-navigation) and register a `beforeNavigate` guard. Perk replaces the page and its layouts when the visit goes ahead. |
| Let a child editor update a parent’s draft | Declare the prop with [`$bindable()`](/docs/pages-and-routes/#sharing-component-state) and bind it to writable state in the parent. |
| Call Rust from a browser interaction | Declare [typed operations](/docs/data-sources/#typed-remote-operations) in `src/operations.toml`. Generate TypeScript declarations with `perk types --operations`. |

## Build a native reading screen

The [reader example](https://github.com/nicholas-johnson/perk/tree/v0.8.0/examples/reader) keeps the catalogue, navigation and controls in native views. A bundled document handles text layout and scrolling. The reader reports the visible paragraph to the host, so the app can reopen at the same place after the font size changes.

1. Choose a bundled document or a trusted HTTPS origin and declare the [messages the WebView can exchange](/docs/native-screens/#embedded-documents).
2. Store display settings with [preferences](/docs/native-screens/#preferences-and-background-saves). Use a background save for progress that should reach the server.
3. Add [tabs and verified links](/docs/native-screens/#tabs-and-platform-integrations) when the app needs them. Domain verification and push delivery require setup with the platform providers.

The server runs compiled Rust. The web page receives JavaScript for the interactions it uses. The native app owns navigation and can present or dismiss the document like any other screen.
