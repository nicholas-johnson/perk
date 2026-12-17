# Native apps

[Roadmap](README.md) · Coordinate with [P1](p1-svelte-syntax.md) and [P3](p3-forms-and-data.md)

A route can have a web page, a phone screen or both. Keep the shared route and Rust data source while allowing each view to request its own fields. The [native compiler](../crates/perk-compiler/src/native.rs) produces a screen document bundled with the app. SwiftUI and Jetpack Compose draw the controls.

## Native by design

The native app owns startup, navigation, screen composition and lifecycle. Perk should let developers use anything they could use in a hand-written iOS or Android app, including platform views, native SDKs, system services and custom Swift or Kotlin code. The shared widget catalogue is a starting point. Platform-specific capabilities can be useful even when only one platform offers them.

A WebView is one such platform view. It can fill the available screen when that suits the task. The distinction is who owns the app. The native navigation stack presents and dismisses the view and handles Back. Embedded content can manage its own focus, selection and scrolling. Wrapping the entire website and its navigation in a WebView falls outside this design.

The native runtime must work without a browser or JavaScript engine. Embedded content may run its own JavaScript under an explicit policy. Apps that never request web content should incur no bridge or browser asset cost.

### Opt-in WebView widget

- Let an app declare a trusted HTTPS origin or bundle local assets. Make navigation, permissions and access to native capabilities explicit.
- Provide typed, versioned messages in both directions. Validate the active document, sending frame, origin, payload size and message schema. Let each app define its own messages and decide which operations to authorise.
- Preserve view identity across native updates. Expose readiness, failure, suspension, dismissal and renderer loss. Invalidate the bridge on navigation and disposal.
- Test with local fixtures. Verify that focus survives a native control update, a stale message is ignored and a failed load can recover.

The [WebView widget](../site/src/routes/docs/native-screens.md#embedded-documents) is implemented in the development checkout. A general native extension API remains a proposal. Applications own the content, service integrations, identity rules and persistence policies.

## Shared syntax

For each new portable construct, define the expected value or action in [perk-native-spec](../crates/perk-native-spec). Add test vectors and implement them in [Swift](../crates/perk-cli/native/ios) and [Kotlin](../crates/perk-cli/native/android) before advertising support.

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

See [native delivery](native-delivery.md) for tabs, verified links, sign-in and optional notifications. Preferences support replay of explicitly retryable writes. Store purchases, durable content downloads and submission automation remain separate decisions. Keep screen changes in app releases.

## Compatibility checks

Version incompatible screen document changes. Test an older installed client against a newer server, including the minimum-version response. Verify that a phone-only route generates no implicit browser assets. Track resources deliberately bundled for an embedded view separately. Check that each view receives only its own fields. See [native screens](../site/src/routes/docs/native-screens.md) for current behaviour.
