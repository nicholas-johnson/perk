# P7 · Syntax and reactivity

[Roadmap](README.md) · Implemented in Perk 0.9

Rust renders the initial page. The compiler lowers portable template expressions to Rust and browser code. Native expressions use the same value rules. Browser promises and DOM animations stay on the web.

## Rendering contract

| Feature | Initial HTML and scripts disabled | With JavaScript |
| --- | --- | --- |
| Reactive regions inside a server `{#each}` | Rust renders each row, including the initial conditional branch. | Each occurrence reads its own item and index. Keyed list moves preserve edits, focus and selection. |
| Conditional spreads | Rust chooses the values of known keys. | State changes update those attributes or props. |
| Component choices | Rust renders one statically imported component. | Changing the condition switches branches. |
| `in:`, `out:`, `transition:` | Content is visible. CSS entrances respect reduced motion. | Removed elements with an exit become inert and animate for 160 ms unless reduced motion is requested. |
| `{#await}` | The pending branch remains visible. | A named promise or script function supplies the result or error. Late responses are ignored. |

## Row scope and events

```svelte
<script>
  import { items } from "$sources";
  let selected = $state(-1);
</script>
<DataSource source={items} load="server">
  {#each data.items as item, i}
    <button onclick={() => selected = i}>Select</button>
    {#if selected === i}<p>{item.name}</p>{/if}
  {/each}
</DataSource>
```

A block shares its compiled render function across rows. Each occurrence gets an escaped JSON comment beside its marker containing the row fields it reads, including when its initial branch is empty. Preserve these comments during deployment. As with the existing `data-perk-row` handler attributes, anyone can inspect the data. Keep secrets out of view structs.

Delegated events follow the composed event path from the target outwards. Calling `stopPropagation()` skips ancestor handlers. Calling `preventDefault()` still allows them to run.

## Portable values and bounded choices

- `&&` and `||` short-circuit and return the selected operand in Rust, browser templates, Swift and Kotlin. **Migration** — `0 && "ready"` now renders `0`. Use `!!(a && b)` for a boolean or `{#if a}…{/if}` to hide a falsy value.
- `{...(busy ? waiting : ready)}` chooses literal objects or dedicated constant records with the same known keys. Event and style attributes stay explicit. See [components](components.md).
- `<svelte:component this={compact ? Small : editing ? Editor : Full} />` resolves each import at build time. Arbitrary runtime names and server JavaScript are unsupported.
- Choose bare `fade` or `fly` per direction, for example `in:fly out:fade`, or use `transition:fade` in both directions. Exits apply to removed nodes. Reused elements keep their identity.

## Browser promises

```svelte
<script>
  async function connection() {
    return navigator.onLine ? "Online" : "Offline";
  }
</script>
{#await connection()}
  <p>Connection status unavailable.</p>
{:then status}
  <p>{status}</p>
{:catch error}
  <p>{error.message}</p>
{/await}
```

Declare the task in the page script before the block. Use one `{:then}` and an optional `{:catch}`, each with at most one binding. Keep promises outside repeated or conditional regions. The browser tracks synchronous state reads and invalidates older runs on changes or navigation. Use a server-loaded source for essential content. `{@html}` stays restricted to trusted server fields.

## Verification

The [reactivity fixture](../examples/test-pages/src/routes/reactivity.perk) exercises server row selection, event propagation, conditional attributes, transitions, promise races and failures. The [browser tests](../examples/test-pages/tests/editor.cjs) also check keyed insertions and moves, reduced motion and scripts disabled, serving the compiled Rust binary with an empty `PATH`. The [parity tests](../examples/test-pages/tests/parity.rs) compare every server block occurrence with the browser renderer. The [shared expression vectors](../crates/perk-cli/native/vectors/expressions.json) cover selected operand values across Rust, Swift and Kotlin.
