# P15 · Native maturity

[Roadmap](README.md) · Planned after [P14](p14-mobile-components.md)

Exercise [mobile components](p14-mobile-components.md) and [native extensions](p9-native-extensibility.md) on physical iOS and Android devices. Use platform SDKs for camera capture, resumable downloads and purchase integration. Keep navigation and lifecycle native. Embedded web content remains optional.

## Acceptance checks

- Run the [device checklist](../examples/native-controls/README.md) on phones and tablets. Check permission denial and revocation, rotation, large text, backgrounding and restoration.
- Cancel camera work on disposal. Resume interrupted downloads and prevent access from a different signed-in account.
- Exercise purchase, cancellation and restore in store sandboxes. Applications own entitlements, expiry, credentials and submission. Test older installed clients against newer servers.
