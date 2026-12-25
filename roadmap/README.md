# Perk roadmap

Perk should feel familiar to Svelte developers. The compiler turns the first web render into Rust, emits JavaScript for browser interactions and describes phone screens for SwiftUI and Jetpack Compose.

Perk 0.7 completed P0 through P3. [P4](p4-routing-and-navigation.md) and [P5](p5-advanced-features.md) are implemented in Perk 0.8. For shipped features and current limitations, see the [website roadmap](../site/src/routes/docs/roadmap.md#what-exists-today).

## Milestones

| Priority | Work | First proof |
| --- | --- | --- |
| [P0](p0-compiler-and-runtime.md) | Compiler scope and JavaScript budgets | A counter ships no router or data loader |
| [P1](p1-svelte-syntax.md) | Svelte expressions, bindings and TypeScript | A quantity editor has the same initial total with scripts on or off |
| [P2](p2-reactivity-and-components.md) | DOM updates, component state and lifecycle | Reordering a list keeps an edited input alive |
| [P3](p3-forms-and-data.md) | Enhanced forms and targeted refreshes | One Rust profile action serves plain HTML, enhanced HTML and native clients |
| [P4](p4-routing-and-navigation.md) | Routing and optional navigation | Opening a URL directly and following a link produce the same document |
| [P5](p5-advanced-features.md) | Streaming, helpers and typed operations | A slow resolver can finish after useful HTML reaches the reader |

The [P5 measurements](p5-advanced-features.md#proxy-measurements) cover proxy buffering, JavaScript costs and batched requests.

## Released in Perk 0.9

Perk 0.9 ships P6 through P10 together with [Perk Test](../site/src/routes/docs/testing.md). Parallel streaming is experimental. Direct DOM updates were benchmarked separately. See the [upgrade guide](../site/src/routes/docs/perk-0-9.md).

| Priority | Release | Work | Acceptance example |
| --- | --- | --- | --- |
| [P6](developer-tools.md) | 0.9 | Developer tools, inferred types, accessibility and starters | Fix an incorrect component prop in an unsaved file and follow a projected field to its Rust definition |
| [P7](p7-syntax-and-reactivity.md) | 0.9 | Syntax and reactivity | A reactive expression in a server-rendered loop updates only its own row |
| [P8](p8-assets-and-performance.md) | 0.9 | Assets and rendering performance | Two pages reuse the same responsive images with zero selection JavaScript |
| [P9](p9-native-extensibility.md) | 0.9 | Native extensibility and adaptive layouts | A custom native control keeps state across rotation |
| [P10](p10-application-architecture.md) | 0.9 | Routing, data and deployment | A shared layout survives a visit and drops private data on sign-out |

## Towards 1.0

Perk 0.18 adds offline collections, ordered activity, typed actions and device integrations. Perk 0.17 added native component state, independent and dependent reads, expression timers and offline replay. Perk 0.16 added shared native controls, profile checks and streaming uploads. Perk 0.15 added optional module bundling and incremental asset builds. Perk 0.14 added Mac build diagnostics, HTTP service tests and upgrade checks. Perk 0.13 added a seek slider, programmatic seeking and playback events to native Audio. Perk 0.12 added keyboard navigation and locally signed macOS builds (P17c and P17d) and conditional browser modules (P22). Perk 0.11 introduced offline text, purchases, responsive layouts, the macOS preview, typed request state, route guards and persistent layout subscriptions. Physical device, tablet and store checks remain open. P17.1 adds automated production checks. Manual screen reader checks remain open. P18 defines the [compatibility policy](../site/src/routes/docs/compatibility.md) and tests upgrades and rollback. P23 and P23.1 ship [optional browser module processing](p23-asset-processing.md) in 0.15.

| Priority | Milestone | Work |
| --- | --- | --- |
| [P11](p11-performance.md) | Rendering performance | Generate direct text and attribute updates and stabilise parallel streaming. |
| [P12](p12-developer-experience.md) | Developer experience | Check TypeScript in templates, infer more Rust types and support rename and refactoring. |
| [P13](p13-svelte-syntax.md) | Svelte syntax parity | Expand spreads, props, transitions and portable expressions. |
| [P14](p14-mobile-components.md) | Mobile components | Free native widget names for web imports and expand the shared iOS and Android controls. |
| [P15](p15-native-maturity.md) | Native maturity | Test physical devices and integrate camera capture, offline downloads and purchases. |
| [P16](p16-responsive-layouts.md) | Responsive native layouts | Adapt grids, styles and list-detail navigation to the window on phones and tablets. |
| [P17](p17-native-desktop.md) | Native desktop apps | Build and test SwiftUI apps for macOS. Windows is a follow-up. |
| [P17.1](p17-1-production-readiness.md) | Production readiness | Run security, accessibility and proxy tests against a local HTTP service. |
| [P18](p18-stability.md) | 1.0 stability | Check the documented interfaces, packaged applications and server rollback before release. |
| [P19](p19-request-scoped-state.md) | Typed request-scoped state | Share typed Axum extensions across request handlers and track personalised reads for caching. |
| [P20](p20-route-guards.md) | Route guards and route-level middleware | Apply nested guards before loading protected page or layout data for HTML and data requests. |
| [P21](p21-persistent-layout-lifecycle.md) | Persistent layout lifecycle | Keep layout effects alive across compatible visits and dispose of them on removal or identity change. |
| [P22](p22-browser-module-lifecycle.md) | Browser module lifecycle | Mount browser modules on demand and clean up across navigation and document restoration. |
| [P23](p23-asset-processing.md) | Optional asset processing | Discover browser modules and integrate external build tools with rebuilds and fingerprinted assets. |
| [P23.1](p23-asset-processing.md#p231--incremental-asset-builds) | Incremental asset builds | Reuse unchanged bundles, batch esbuild entries and skip redundant Tailwind runs. |

## Native screens in Perk 0.16

Fictionite proposed these changes to [share more code across phone screens](native-apps.md#sharing-code-across-phone-screens). Perk 0.16 includes P24–P32 for iOS and Android. See the [native screen guide](../site/src/routes/docs/native-screens.md#profiles-commands-and-refresh) and [credit demo](../examples/native-controls/README.md#credit-demo). The individual milestones include device checks for adopting these features.

| Priority | Milestone | Work |
| --- | --- | --- |
| [P24](p24-native-support-files.md) | Native support files | Keep a shared helper in both builds after removing the view that used to supply it. |
| [P25](p25-native-themes.md) | Named themes and typography | Switch colours, fonts and type sizes for built-in widgets and custom controls together. |
| [P26](p26-native-identity.md) | Native requests and private state | Switch profiles under one token, reject stale replies and verify the expected profile on the server. |
| [P27](p27-native-action-results.md) | Structured native action results | Post JSON, handle field errors and conflicts, and check a receipt after a lost response. |
| [P28](p28-native-data-refresh.md) | Native data refresh and privacy | Refresh by name, invalidate after writes, hide stale values and pause polling off screen. |
| [P29](p29-native-forms.md) | Native forms from server data | Keep edits through refreshes, focus invalid fields and update related values together. |
| [P30](p30-native-view-values.md) | Records and lists in `NativeView` | Generate Swift and Kotlin types for structured properties and events. |
| [P31](p31-native-site-navigation.md) | Cross-site navigation | Open a route on an allowed site after checking unsaved edits and preserve the saved home. |
| [P32](p32-native-uploads.md) | Streaming native uploads | Upload large files with bounded memory, progress and cancellation. |

## Native composition in Perk 0.17

[Native composition (P33–P37)](native-composition.md) follows Fictionite’s migration to 0.16. The first test puts two copies of the same editor on a screen. Each copy loads a different record and keeps its own draft, loading status and save result. The [upgrade guide](../site/src/routes/docs/perk-0-17.md) covers field selection, keyed state, independent and dependent reads, dynamic polling and ways to inspect and replay a screen without a device.

## Parallel work

- [Developer tools](developer-tools.md) share the compiler’s diagnostics and type projections. Run the editor tests when changing syntax.
- [Native apps](native-apps.md) tracks shared language changes and phone-specific capabilities.
- [Assets, deployment and server APIs](platform.md) covers build-time work and Rust hosting.

## How to decide what belongs in Perk

**Perk provides reusable capabilities.** A feature belongs in the framework when an unrelated application can use it without adopting the original application's data model, endpoints or business rules. Keep service adapters, credentials, application policies and migration plans in the consuming project. Demonstrate new capabilities with self-contained examples and synthetic data.

| Feature | Decision |
| --- | --- |
| A template expression affects initial HTML | Compile it to Rust. Add equivalent browser code only if the result can change. |
| A feature needs the DOM | Include the relevant code only on routes that use it. Keep links and forms usable without scripts. |
| A phone screen uses the same expression | Check it against the native reference evaluator and both platform implementations. |
| An expression requires arbitrary JavaScript during SSR | Reject it with a useful diagnostic. Suggest a Rust resolver field or move browser behaviour into a handler. |

Keep Node confined to optional development tooling and tests. The deployed server runs compiled Rust without a JavaScript engine. The compiler must preserve separate field projections for web and native views.

**Native apps can use the full platform.** SwiftUI and Jetpack Compose own the app shell, navigation and lifecycle. A screen can incorporate any capability a native app can use, including a WebView. Perk’s native runtime works without a browser or JavaScript engine. See [the native design principle](native-apps.md#native-by-design).

Use Svelte spelling where the behaviour matches. Document any supported subset and fail at compile time when code falls outside it. Keep the current restriction on raw HTML from client state.
