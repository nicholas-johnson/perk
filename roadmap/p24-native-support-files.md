# P24 · Native support files

[Roadmap](README.md) · Fictionite · [Released in 0.16.0](../site/src/routes/docs/native-screens.md#support-files-and-typed-values) · [Native extensibility](p9-native-extensibility.md)

The [CLI](../crates/perk-cli/src/native/extensions.rs) reads `ios_support` and `android_support` under `[native]`. It copies listed helpers from `native/ios` or `native/android` once per build. The [rating control](../examples/native-controls/src/routes/shared.native.perk) uses a separate helper on each platform. `NativeView` declarations still determine which view implementations ship.

## Acceptance checks

- Build two controls that call one shared helper. Remove every use of the first control and regenerate both projects. The second control still builds and the removed implementation is gone.
- Remove the final control. The listed helper remains, without registering a view or enabling view permissions. Remove the listing and verify the next build drops the helper.
- Report missing files, paths outside the target's source directory, symlinks and filename collisions before writing the project.
