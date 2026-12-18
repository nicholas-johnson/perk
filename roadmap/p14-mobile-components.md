# P14 · Mobile components

[Roadmap](README.md) · Controls released in Perk 0.10 · Physical device checks pending

Build shopping, social, productivity and settings screens in `.native.perk` without writing app-specific Swift or Kotlin. Start with the [existing widgets](../site/src/routes/docs/native-screens.md#widgets) and keep the same screen usable on iOS and Android.

## Delivery phases

| Phase | Work | Verification |
| --- | --- | --- |
| 14a | Separate web imports from native widget names | Compile every registered name as a web component and check editor operations |
| 14b | Bind form controls and selections | Compare Rust, Swift and Kotlin screen vectors. Exercise Todos, Shipping and Reader |
| 14c | Add layout, navigation, feedback and presentation | Check the shared catalogue, state restoration and accessible dismissal |
| 14d | Add media and reusable components | Verify optional permissions and component integrations on both platforms |
| 14e | Verify applications and document behaviour | Build generated projects and record outstanding device checks |

## Free web component names first

The [parser](../crates/perk-compiler/src/parse.rs) resolves [native widget names](../crates/perk-compiler/src/native.rs) using the target file. The web import regression test iterates over the full native widget registry.

- In web pages, layouts and components, resolve `import Button from "$lib/Button.perk"` and `<Button>` like any other component. Apply the same rule to every current and future native widget name. Report a missing import for an unknown component. Keep `<DataSource>` available on both targets.
- In `.native.perk` files, keep built-in widget validation, bindings and native style rules. Continue rejecting imports across targets.
- Use the same resolution rules in the compiler, `perk check` and the language server. Check diagnostics, completion, go-to-definition and rename with unsaved edits. Update the [native screen guide](../site/src/routes/docs/native-screens.md#widgets) when the restriction is lifted.

## Component catalogue

The Perk 0.10 compiler recognises 50 built-in widgets, including 37 additions. Run the [catalogue](../examples/native-controls/README.md) on either platform. The [control guide](../site/src/routes/docs/native-screens.md#mobile-controls) describes values and events. The four specialised views are reusable example components backed by `NativeView`. Their sample integrations cover a map pin, two comparison bars, a ring drawing and styled text. Android opens a maps application and iOS embeds a MapKit view.

| Priority | Area | Components and behaviour |
| --- | --- | --- |
| High | Boolean input | `Toggle`, `Checkbox` |
| High | Selection | `Picker`, `RadioGroup`, `SegmentedControl` |
| High | Numeric input | `Slider`, `Stepper` with bounds and step sizes |
| High | Dates and times | `DatePicker`, `TimePicker` with localised display and documented bound values |
| High | Feedback | `Progress`, `Spinner`, `Alert`, `Confirm` controlled by screen state |
| High | Presentation | `Sheet`, `Dialog`, `Menu` with dismissal and focus restoration |
| High | Layout | `Spacer`, `Divider`, `Grid`, `Overlay` |
| High | Navigation and search | `Toolbar`, `ToolbarItem`, `SearchField` |
| Medium | Display | `Icon`, `Badge`, `Avatar` |
| Medium | Lists | `Section`, `SwipeAction`, `Disclosure` |
| Medium | Scrolling | Horizontal scrolling in `Scroll`, `Pager`, `Carousel` |
| Medium | Transient feedback | `Toast`, `Snackbar` |
| Medium | Media | `Video`, `Audio`, `PhotoPicker`, `Camera` |
| Lower | Specialised views | `Map`, `Chart`, `Canvas`, `RichText` |

## How to deliver the controls

- Use built-in SwiftUI and Jetpack Compose widgets for platform interaction, layout and accessibility. Define typed values, bindings, events and allowed children. Extend existing controls with focus management, keyboard actions, disabled and read-only states, accessibility attributes and gestures such as long press and swipe. Provide accessible alternatives to gestures.
- Ship reusable `.native.perk` components for patterns such as cards, avatars, badges, empty states and settings rows. Compose them from the shared controls.
- Use [NativeView](p9-native-extensibility.md) for specialised SDK integrations. Provide shared Perk components for the catalogue entries that need platform code. Keep optional SDKs and permissions out of apps that do not use them. Cover camera capture and permission changes on physical devices in [P15](p15-native-maturity.md).

## Verification status

- **14a** has [paired route tests](../crates/perk-compiler/src/tests.rs), [editor tests](../crates/perk-compiler/src/tooling/tests.rs) and [browser coverage](../examples/native-controls/tests/catalogue.cjs).
- **14b** uses a [shared screen](../crates/perk-native-spec/screens/controls.native.perk) to test typed input, selection containing a comma and sheet dismissal in all three evaluators.
- **14c and 14d** have [runnable examples](../examples/native-controls/src/routes) and project generation checks for permissions, optional modules and app-provided views. Perk 0.10 captures a preview-sized JPEG on Android. [P15](p15-native-maturity.md) adds full-resolution capture. The playback example requires application-supplied HTTPS URLs.
- **14e** remains open for [device checks](../examples/native-controls/README.md#device-checks), including VoiceOver, TalkBack, keyboard interaction, large text, reduced motion, rotation, backgrounding, camera permission changes, real media playback and restart persistence. Track results alongside [P15](p15-native-maturity.md).

## Acceptance checks

- Compile paired web and native routes that both use `Button`, `Screen` and `Picker`. Verify the imported web components render their own HTML and handle browser updates. Verify the native screen emits the corresponding widgets and rejects invalid attributes. Run the web import test against every registered widget name.
- Replace the symbol button in [Todos](../examples/todos/src/routes/index.native.perk) with a checkbox that still submits the toggle action. Use a bounded stepper and a pickup or post picker in [Shipping](../examples/test-pages/src/routes/shipping.native.perk). Show the selected reading preferences in [Reader](../examples/reader/src/routes/chapter/[slug].native.perk) and preserve them across restarts.
- Add shared [native spec](../crates/perk-native-spec) vectors for values and events. Run them in Swift and Kotlin. Check focus, selected values and event delivery after list reordering, rotation and dismissal.
- Document each control with a runnable example for both platforms. Check large text, VoiceOver, TalkBack, keyboard navigation and reduced motion. Test cancellation, permission denial and resource cleanup for media controls.
