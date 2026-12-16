# P1. Support everyday Svelte syntax

[Roadmap](README.md) · [Previous milestone](p0-compiler-and-runtime.md) · [Next milestone](p2-reactivity-and-components.md)

**Implemented.** See the [quantity editor](../examples/test-pages/src/routes/quantity.perk), [server-only receipt](../examples/test-pages/src/routes/receipt.perk) and [TypeScript guide](typescript.md).

```perk title=quantity.perk
<script lang="ts">
  let quantity: number | undefined = $state(1);
  let discount = $state(false);
  let price = $derived(discount ? 10 : 12);
  let total = $derived((quantity ?? 0) * price);
</script>

<label>Quantity <input type="number" min="0" bind:value={quantity} /></label>
<label>Discount <input type="checkbox" bind:checked={discount} /></label>
<p class="total" class:large={quantity >= 10}>Total £{total}</p>
```

Clearing the number input yields `undefined`. The nullish fallback preserves zero. The compiler inlines derived expressions, tracks state dependencies and batches changes to each consuming block. Simple bound controls update in place. The receipt ships no JavaScript or inline JSON. SwiftUI and Compose use the shared expression vectors and the existing text edit action for native bindings.

## Delivered features

| Step | Compiler work | Regression case |
| --- | --- | --- |
| 1 | Extend [the expression grammar](../crates/perk-compiler/src/expr.rs) and [Rust value semantics](../crates/perk/src/js.rs) together | Operator precedence, string concatenation, division by zero and short-circuit evaluation |
| 2 | Lower class directives, empty lists and local constants in both renderers | An empty list becomes populated and returns to empty |
| 3 | Track dependencies through derived expressions | A derived value depending on another derived value updates once per batch. Cycles produce diagnostics. |
| 4 | Generate input handlers and native control updates | Text, checkbox and numeric edits preserve the expected value type |
| 5 | Erase supported TS annotations and emit projected types | Browser types exclude fields used only by Rust |

## Verification

The [parity suite](../examples/test-pages/tests/parity.rs) compares rendered HTML and exercises generated handlers. The [budget check](../.github/scripts/browser-budget.py) starts the compiled examples without tools on the server path. The quantity fixture includes arithmetic edge cases and a projected server data source. It ships 13,299 B of uncompressed JavaScript and 54 B of inline JSON. The server-only receipt ships zero bytes of each.

## Scope

- Bind one writable state name to a text, numeric or checkbox input, a textarea or a native text field. A simple binding patches the existing control. Elements with additional dynamic attributes still use block replacement.
- Use a separate declaration for each pure derived value. Assignments, calls, browser globals, cycles and shadowed dependencies are diagnosed. Use `{@const}` inside a source to derive values from a row.
- TypeScript erasure checks syntax. Generated resolver leaves are `unknown` until narrowed. See [TypeScript support](typescript.md).
- Native operators and text edits are exercised by the shared [reference vectors](../crates/perk-cli/native/vectors). DOM directives stay web-only.
