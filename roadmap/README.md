# Perk roadmap

Perk should feel familiar to Svelte developers. The compiler turns the first web render into Rust, emits JavaScript for browser interactions and describes phone screens for SwiftUI and Jetpack Compose.

This is a proposed implementation order based on Perk 0.6. For shipped features and current limitations, see the [website roadmap](../site/src/routes/docs/roadmap.md#what-exists-today). Examples here describe intended behaviour.

## Milestones

| Priority | Work | First proof |
| --- | --- | --- |
| [P0](p0-compiler-and-runtime.md) | Compiler scope and JavaScript budgets | A counter ships no router or data loader |
| [P1](p1-svelte-syntax.md) | Svelte expressions, bindings and TypeScript | A quantity editor has the same initial total with scripts on or off |
| [P2](p2-reactivity-and-components.md) | DOM updates, component state and lifecycle | Reordering a list keeps an edited input alive |
| [P3](p3-forms-and-data.md) | Enhanced forms and targeted refreshes | One Rust profile action serves plain HTML, enhanced HTML and native clients |
| [P4](p4-routing-and-navigation.md) | Routing and optional navigation | Opening a URL directly and following a link produce the same document |
| [P5](p5-advanced-features.md) | Streaming, helpers and typed operations | A slow resolver can finish after useful HTML reaches the reader |

P0 through P3 are complete. Next up is [P4](p4-routing-and-navigation.md). Each P5 proposal needs its own evidence before adoption.

## Parallel work

- [Developer tools](developer-tools.md) can start with compiler diagnostics in P0.
- [Native apps](native-apps.md) tracks shared language changes and phone-specific capabilities.
- [Assets, deployment and server APIs](platform.md) covers build-time work and Rust hosting.

## How to decide what belongs in Perk

| Feature | Decision |
| --- | --- |
| A template expression affects initial HTML | Compile it to Rust. Add equivalent browser code only if the result can change. |
| A feature needs the DOM | Include the relevant code only on routes that use it. Keep links and forms usable without scripts. |
| A phone screen uses the same expression | Check it against the native reference evaluator and both platform implementations. |
| An expression requires arbitrary JavaScript during SSR | Reject it with a useful diagnostic. Suggest a Rust resolver field or move browser behaviour into a handler. |

Keep Node confined to optional development tooling and tests. The deployed server runs compiled Rust without a JavaScript engine. Native apps contain no WebView or JavaScript runtime. The compiler must preserve separate field projections for web and native views.

Use Svelte spelling where the behaviour matches. Document any supported subset and fail at compile time when code falls outside it. Keep the current restriction on raw HTML from client state.
