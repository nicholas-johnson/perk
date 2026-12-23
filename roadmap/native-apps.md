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

The [WebView widget](../site/src/routes/docs/native-screens.md#embedded-documents) is implemented in Perk 0.8. Perk 0.9 adds [app-defined native views](p9-native-extensibility.md). Applications own the content, service integrations, identity rules and persistence policies.

## Shared syntax

For each new portable construct, define the expected value or action in [perk-native-spec](../crates/perk-native-spec). Add test vectors and implement them in [Swift](../crates/perk-cli/native/ios) and [Kotlin](../crates/perk-cli/native/android) before advertising support.

| Construct | Native behaviour |
| --- | --- |
| Arithmetic, ternaries and nullish fallback | Evaluate using the same value rules as the web compiler |
| Pure `$derived` | Recompute from screen state or projected fields |
| `<TextField bind:value={draft} />` | Update the draft through the native edit action |
| Keyed rows | Preserve the identity of controls when records move |
| DOM references and browser effects | Report a compile error in a phone screen |

## Delivery checks for 0.8

1. **Universal Links and Android App Links.** Verify the configured host association and the browser fallback for web-only pages. Test cold launch and a running app.
2. **File uploads.** Native pickers submit multipart Rust actions. Test cancellation, size limits, validation and interrupted requests.

## [P9](p9-native-extensibility.md) in Perk 0.9

1. **Adaptive layouts.** `<Row adaptive>` follows compact widths and accessibility text settings. Generated iOS projects target iPhone and iPad, with portrait and landscape support.
2. **Native extensions.** `<NativeView>` generates typed bindings to app-provided SwiftUI and Compose controls. The [location example](../examples/native-controls) demonstrates permission handling and cleanup.

See [native delivery](native-delivery.md) for tabs, verified links, sign-in and optional notifications. Preferences support replay of explicitly retryable writes. P15 adds purchases and private offline text downloads. Applications own verification, retention and submission. Keep screen changes in app releases.

## Planned mobile components

[P14](p14-mobile-components.md) lets web imports use native widget names and expands the shared controls for iOS and Android. [P15](p15-native-maturity.md) tracks physical phone, tablet and sandbox acceptance.

## Compatibility checks

Version incompatible screen document changes. Test an older installed client against a newer server, including the minimum-version response. Verify that a phone-only route generates no implicit browser assets. Track resources deliberately bundled for an embedded view separately. Check that each view receives only its own fields. See [native screens](../site/src/routes/docs/native-screens.md) for current behaviour.

[P16](p16-responsive-layouts.md) adds window-aware expressions, responsive style rules, adaptive grids and split views for phones and tablets.

## Sharing code across phone screens

Fictionite found the same theme and request helpers in many Swift and Kotlin view files. That puts [shared support files](p24-native-support-files.md), [themes](p25-native-themes.md) and [requests scoped to the active profile](p26-native-identity.md) first.

Use the [credit demo](../examples/native-controls/README.md#credit-demo) to test the [first five changes](README.md#native-screens-in-perk-016) together. Show a credit balance and a custom control in two themes. Switch profiles during a load, then lose the response to a spend. Check the [receipt](p27-native-action-results.md) and [refresh the balance](p28-native-data-refresh.md) before enabling another spend. The app defines profile membership, records transactions and decides when spending is allowed.

Run the same scenario on iOS and Android. Use the [shared test vectors](../crates/perk-native-spec) for portable behaviour and the [device checklist](../examples/native-controls/README.md#device-checks) for appearance, focus and lifecycle.
