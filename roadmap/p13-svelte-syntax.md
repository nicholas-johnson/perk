# P13 · Svelte syntax parity

[Roadmap](README.md) · Released in Perk 0.10

## Component props

Use `let { label: text = "Change", ...rest } = $props()` to accept a public `label` and use `text` inside the component. Aliases also work with `$bindable()`. A component can forward the remaining known props with `<button {...rest}>{text}</button>` or pass them to a child component. The compiler expands those attributes per call site. See [SyntaxButton](../examples/test-pages/src/lib/SyntaxButton.perk) and the [component guide](components.md).

A rest binding is for forwarding. Arbitrary property access or enumeration and forwarding an entire unknown resolver record are unsupported. Write event handlers explicitly. A forwarded handler goes to the element receiving the rest props. Spreads cannot create event handlers from strings or inject styles or `srcdoc`.

## Attribute precedence and removal

On HTML elements, a conditional spread may change keys. For example, `<button {...(busy ? {disabled: true} : {title: "Save"})}>Save</button>` loses its title while disabled. The same rule applies to Rust HTML and browser updates.

1. Bindings and explicit attributes take priority regardless of position.
2. Among literal and constant spreads, the last occurrence of a key wins. Conditional spreads reserve the union of both branches, removing keys absent from the selected branch.
3. A component's forwarded rest props fill unclaimed attributes at the forwarding site. Component conditional spreads still require matching keys.
4. One local object state spread per HTML element can supply remaining safe presentation attributes. Missing and null values remove previous attributes. Resolver paths must select fields explicitly.

## Transitions and portable expressions

`in:`, `out:` and `transition:` accept `fade` and `fly` with literal options. Use non-negative integer milliseconds for `duration` and `delay`, and signed integer pixels for `fly` offsets `x` and `y`. Defaults preserve the 160 ms transition and half-rem vertical movement when no offsets are given. CSS handles entry. Removed elements become inert and are discarded when their exit finishes or is cancelled. Reduced motion skips both effects.

Single-argument `Math.abs`, `Math.ceil`, `Math.floor`, `Math.round` and `Math.trunc` use the same semantics in Rust, JavaScript, Swift and Kotlin. Rounding ties go towards positive infinity. Unsupported calls still fail at compile time. Compute non-portable values in Rust or run browser behaviour inside event handlers. `{@html}` remains restricted to trusted server fields outside browser-rendered regions.

## Acceptance checks

- [x] The [syntax route](../examples/test-pages/src/routes/syntax.perk) and [browser tests](../examples/test-pages/tests/editor.cjs) exercise Rust HTML without scripts, changing keys, event forwarding, explicit overrides, bindings, numeric updates and reduced motion.
- [x] [Component tests](../crates/perk-compiler/src/component.rs) cover nested forwarding, aliases, defaults, bindings and invalid rest uses. [Editor tests](../crates/perk-compiler/src/tooling/refactor.rs) distinguish public keys from local names.
- [x] [Shared expression vectors](../crates/perk-cli/native/vectors/expressions.json) cover negative values, ties and special numbers. [Compiler tests](../crates/perk-compiler/src/tests.rs) cover invalid calls, trusted HTML and projection boundaries.
