---
title: macOS apps
description: Run existing native screens in SwiftUI, test keyboard navigation and build a locally signed Mac app.
section: Core concepts
order: 208
---

A Mac app uses the same [native screens](/docs/native-screens/), Rust sources and actions as the phone apps. SwiftUI draws the window. The Rust server runs separately.

## Run a screen

Use macOS 14 or later with Xcode 15 or later or matching Command Line Tools. From the Perk repository, try Hello.

```sh
cargo run -p perk-cli -- native doctor
cargo run -p perk-cli -- native run macos -p hello
```

Type a name, then press +. Edit the greeting in `examples/hello/src/routes/index.native.perk` and save. When the development server rebuilds, the window reopens the edited screens at their current paths. A server-only rebuild keeps local state. Stop the server with Control-C and quit the app with Command-Q.

In your own project, run `perk native run macos`. The CLI reads the port from `[server] addr` and connects to the loopback address. Use `--no-dev` if you already have a development server running.

## Try the desktop controls

Replace `hello` in the run command with one of these Cargo packages.

| Package | What to try |
| --- | --- |
| `todos` | Type a draft, press Command-R and check that it survives. Tab to Add and press Return. Use Space to toggle the checkbox and Shift-Tab to move back. |
| `navigation-demo` | Open Book 42 and press Command-[ to return to Reading room. Back and Reload also appear in the Navigate menu. |
| `account-demo` | Open Your account, sign in as Alice, change the display name and sign out. Stop the server, try again, restart it and choose Retry. |

Resize the window from 960 to 480 points wide to check compact layouts. Try both light and dark appearance. With VoiceOver on, check that the name field, counter buttons and task checkboxes announce their labels and state. Check focus after returning from a detail screen.

## Build a local app

Set a stable `[native] id` and an HTTPS `server` in [perk.toml](/docs/configuration/#native). Run `perk native build macos` and open `target/perk-native/<package>/macos/release/<package>.app` in Finder. The debug bundle lives one directory above `release`.

Hello uses only local state, so you can try it without a deployed server.

```sh
PERK_NATIVE_SERVER=https://example.invalid cargo run -p perk-cli -- native build macos -p hello
open target/perk-native/hello/macos/release/hello.app
```

For apps with sources or actions, supply a reachable HTTPS server. Release apps keep session tokens in the Keychain. Debug apps forget them on quit to avoid Keychain prompts after ad hoc rebuilds.

Perk creates the icon from a 1024 × 1024 PNG set in `[native] icon` or uses the Perk logo. Each build targets the host Mac and carries an ad hoc signature for local use. Distribution signing and notarisation are separate steps.

## Platform limits

Generation stops and lists the route of each unsupported control, including controls in conditional branches. The Mac runtime lacks `Camera`, `PhotoPicker`, `Audio`, `Video`, `Download`, `Purchase`, `RestorePurchases`, `WebView` and app-specific `NativeView` registrations. Verified links, system authentication sessions and push registration also need mobile platform integration. Ordinary sign-in actions work on the Mac.
