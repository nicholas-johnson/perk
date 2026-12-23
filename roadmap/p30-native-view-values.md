# P30 · Records and lists in NativeView

[Roadmap](README.md) · Fictionite · [Released in 0.16.0](../site/src/routes/docs/native-screens.md#support-files-and-typed-values) · [App-provided native views](../site/src/routes/docs/native-screens.md#app-provided-native-views)

`NativeView` properties and events now support flat records and lists of records or scalars. The [compiler](../crates/perk-compiler/src/native/extension.rs) checks declarations. The CLI generates matching Swift and Kotlin types. Both clients validate dynamic values, so controls can use generated types directly.

## Acceptance checks

- Pass a list of labelled choices to a custom control and return the selected record to the template. Use the same [reference vectors](../crates/perk-native-spec) in Rust, Swift and Kotlin, including an empty list.
- Reject conflicting declarations at build time. Report the offending field or list index for malformed properties without mounting the control. Ignore invalid events and callbacks from disposed controls.
- Regenerate the [existing scalar controls](../examples/native-controls) unchanged and verify their bindings and events.
