# P16 · Responsive native layouts

[Roadmap](README.md) · After [P15](p15-native-maturity.md)

One native screen should work in a narrow window, a tablet in landscape and a resized multitasking window. The compiler, Rust reference evaluator, SwiftUI and Compose implementations ship in Perk 0.11. Physical device acceptance remains open.

| Capability | Acceptance criterion |
| --- | --- |
| Window width | Expressions can read the current width and the compact, medium or expanded category. Resizing preserves screen state. |
| Responsive styles | Rules at the medium and expanded thresholds override earlier rules of equal specificity. A maximum width keeps content centred. |
| App settings | `[native.breakpoints]` in `perk.toml` can override either default (600 and 840 points or dp). The compiler and both runtimes use the same thresholds. |
| Grids | The column count follows the available container width, including inside a detail pane. Large accessibility text uses one column. |
| Split view | The sidebar and detail share one session. Narrow windows show one pane and Back closes the detail. Wide windows show both. |

## Acceptance

Exercise the [reading list](../examples/native-controls/src/routes/library.native.perk) using the [device checks](../examples/native-controls/README.md#responsive-library) on iPhone, iPad, Android phone and tablet. Include portrait, landscape, multitasking, hardware keyboard, large text, VoiceOver and TalkBack. Verify the navigation order and that hidden controls cannot receive focus. Check existing fixed grids and ordinary rows for regressions.

The shared [responsive test document](../crates/perk-cli/native/vectors/responsive.json) exercises the compiler and resolvers at both thresholds. Platform layout, focus and system navigation also need device checks.
