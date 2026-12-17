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

Before 1.0, publish a compatibility policy for templates, crates and installed native clients. Test upgrades, document migrations and audit security defaults, performance budgets and production deployments.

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
