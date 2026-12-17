# P9 · Native extensibility

[Roadmap](README.md) · Implemented in Perk 0.9

## App-provided native controls

`<NativeView>` names a SwiftUI view or Compose function in the application crate. Its literal property and event declarations generate native types and callback bindings at build time. Perk checks the declarations, rejects conflicting contracts and copies only the referenced implementations for the target being built. Dynamic properties keep their scalar types. A bad value leaves the SDK view unmounted. A missing source file stops generation.

The [native screen guide](../site/src/routes/docs/native-screens.md#app-provided-native-views) covers the API. The [native-controls example](../examples/native-controls) uses Core Location and Android's location manager. The user starts one reading. The example reports permission denial or an accuracy estimate and releases the request when the view disappears. The app owns the purpose string and permission declaration. Location coordinates never enter screen state or a server request.

Extensions run with the application's privileges. Only include reviewed app source and manifest fragments. Neither a WebView nor any JavaScript is required. The server continues to send data to a document bundled with the installed app.

## Layout, lifecycle and compatibility

- `<Row adaptive>` follows the platform's compact width and large text settings. An ordinary row stays horizontal. The iOS template supports iPhone, iPad and landscape.
- Keep view identity stable through changes in layout. A disposed host ignores callbacks retained by platform code. Each implementation cancels SDK work and handles application backgrounding.
- Swift and Kotlin tests exercise compact, regular and large-text layouts on the same resolved screen. Shared Rust vectors check typed properties, event updates and false booleans. Both client test suites deliver a permission denial, dispose the host, then verify a late success callback cannot replace the denial. Existing preference tests cover explicit persistence across restart. Screen state alone lasts for the live screen session.
- A version 1 document keeps using its own widgets when a newer response contains additional fields. Both client test suites replay that case with a simulated server. Keep fields used by installed clients available. For a breaking server change use the [minimum supported version](../site/src/routes/docs/native-screens.md#turning-old-apps-away). A new widget ships in an app release.

## Verification

Both generated debug apps built. The Android emulator launched the controls screen at compact width. The platform suites covered denial events and disposal, plus simulated layout changes and compatibility. The emulator stalled before interactive permission and rotation checks. Follow the [device checklist](../examples/native-controls/README.md) for those checks on real hardware.

## Separate decisions

| Capability | Decision and rationale |
| --- | --- |
| Purchases | Applications can integrate a store SDK through native code. Account mapping, verified purchase records, refunds and entitlement decisions depend on the application. Defer a shared purchase API until more than one app exercises those requirements. |
| Offline content | Persist small explicit preferences today. Large downloads need a storage budget, account isolation, cancellation, eviction, licence expiry and offline access rules. Evaluate a file transfer API separately. Keep access and expiry policy in application code. |
| Store submission | Keep the existing signed archive and bundle commands. Let application release tooling own store accounts, credentials, review materials and rollout. No upload runs as part of a build. |

See [native apps](native-apps.md) and [delivery](native-delivery.md).
