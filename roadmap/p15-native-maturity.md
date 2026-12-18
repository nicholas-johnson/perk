# P15 · Native maturity

[Roadmap](README.md) · Perk 0.11 · Device and store acceptance open

## Delivery phases

| Phase | Delivered | Verification |
| --- | --- | --- |
| 15a · Camera lifecycle | SwiftUI cancels work on disposal and handles permission changes. Android uses a temporary private file for full-resolution system camera capture. | Both projects built and launched. Physical captures, permission changes and interrupted capture remain open. |
| 15b · Offline text | `Download` and `App::download` support byte ranges, strong validators, app-private storage, session isolation, restart and deletion. | Swift and Kotlin transfer tests. The iPhone simulator reached 100% and lost access to the first guide after switching accounts. |
| 15c · Non-consumable purchases | `Purchase` and `RestorePurchases` connect to StoreKit 2 and Google Play Billing. `App::purchase` passes evidence to application code. | SDK compilation and mocked approval, rejection and account-change tests. No store transaction performed. |
| 15d · Compatibility and packaging | The compiler checks paths, product identifiers, event types and limits. Generated projects include store dependencies, camera permissions and file sharing only when used. | Rust tests regenerate projects with capabilities removed, enforce minimum client versions and check authenticated downloads and verification. |
| 15e · Field acceptance | [Device checklist](../examples/native-controls/README.md#device-checks) and store procedure below. | Open for physical phones and tablets, real older installed builds and store sandboxes. |

## Verification record

The development build passed 414 Rust workspace tests with four ignored, 51 Swift tests and 57 Kotlin tests. Store-enabled code compiled against the iOS simulator SDK and Android billing library. The [project generation test](../crates/perk-cli/src/native/extensions.rs) checks that removing controls removes their optional dependencies, permissions and UI code.

The generated Native Controls app launched on an iPhone 16 simulator running iOS 18.6 and the Android Medium Phone API 36.1 emulator. On iOS, switching demo accounts after the download completed removed the Open action and reset download progress to zero. Android range resumption and isolation were exercised in automated tests. These runs did not use a physical device or make a store transaction.

## Try the implementation

Build the [Native Controls example](../examples/native-controls/README.md). Its [offline screen](../examples/native-controls/src/routes/offline.native.perk) and [Rust handlers](../examples/native-controls/src/main.rs) use two synthetic identities. The [native guide](../site/src/routes/docs/native-screens.md#offline-text-and-purchases) describes the API and limits.

Downloads run in the foreground. The reader previews the first MiB. Session changes revoke access. Applications own document authorisation, expiry, revocation policy, entitlement verification and retention. A device with no network cannot learn about a server-side revocation until it reconnects.

## Remaining acceptance

Record device, OS, app build, server build, result and reproduction steps for each run. Keep account identifiers, bearer credentials, store proofs, photos and customer content out of the log.

1. On a physical iPhone, iPad, Android phone and tablet run the [controls checklist](../examples/native-controls/README.md). Check large text, VoiceOver or TalkBack, keyboard focus, rotation, backgrounding and restoration.
2. On iOS deny camera access, grant it and revoke it in Settings. On Android cancel the external camera and test an unavailable camera handler. On both platforms leave during capture and upload. Check that no late event updates a new view and that temporary files are cleaned up.
3. Interrupt the guide after one range, restart, resume and open it offline. Replace the server document while paused. Confirm bytes from the old version never appear in the new file. Switch accounts, sign out and check storage isolation.
4. With an application-owned test product, HTTPS verifier and store test identity, run purchase, user cancellation, pending approval, retry after interrupted verification and restore on both platforms. Check that one transaction produces one durable entitlement. Reject revoked, mismatched, replayed by another user and malformed evidence. Restore after reinstall and repeat with a second app account.
5. Against the new server run a supported older build, then raise the minimum version above that build. Verify the upgrade message, rejection before writes and recovery after rollback. Older clients keep their bundled screens.
