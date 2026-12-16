# Native apps

[Roadmap](README.md) · Coordinate with [P1](p1-svelte-syntax.md) and [P3](p3-forms-and-data.md)

A route can have a web page, a phone screen or both. Keep the shared route and Rust data source while allowing each view to request its own fields. The [native compiler](../crates/perk-compiler/src/native.rs) produces a screen document bundled with the app. SwiftUI and Jetpack Compose draw the controls.

## Shared syntax

For each new construct, define the expected value or action in [perk-native-spec](../crates/perk-native-spec). Add test vectors and implement them in [Swift](../crates/perk-cli/native/ios) and [Kotlin](../crates/perk-cli/native/android) before advertising support.

| Proposed construct | Native behaviour |
| --- | --- |
| Arithmetic, ternaries and nullish fallback | Evaluate using the same value rules as the web compiler |
| Pure `$derived` | Recompute from screen state or projected fields |
| `<TextField bind:value={draft} />` | Update the draft through the native edit action |
| Keyed rows | Preserve the identity of controls when records move |
| DOM references and browser effects | Report a compile error in a phone screen |

## Platform priorities

1. **Universal Links and Android App Links.** Resolve a verified URL to a screen and its parameters. Define the browser fallback for web-only pages. Test cold launch and a running app.
2. **File uploads.** Connect native pickers to multipart Rust actions. Test cancellation, size limits, validation and interrupted requests.
3. **Adaptive layouts.** Cover rotation, larger text and tablet widths while retaining the same data contract.
4. **Native extensions.** Define typed properties, events and lifecycle for app-provided Swift and Kotlin widgets. Keep bundled screens reproducible.

Defer push notifications, purchases, offline writes and store submission automation until an application requires them. Keep screen changes in app releases.

## Compatibility checks

Version incompatible screen document changes. Test an older installed client against a newer server, including the minimum-version response. Verify a phone-only route emits zero browser assets and that neither view receives fields used exclusively by the other. See [native screens](../site/src/routes/docs/native-screens.md) for current behaviour.
