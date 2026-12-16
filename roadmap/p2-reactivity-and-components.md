# P2. Preserve the user's work during updates

[Roadmap](README.md) · [Previous milestone](p1-svelte-syntax.md) · [Next milestone](p3-forms-and-data.md)

**Complete.** The [editable records example](../examples/test-pages/src/routes/editor.perk) starts with three records rendered by Rust. Editing a title, reordering the list and refreshing the data preserve the input node, draft, focus and selection. Removing the row runs its cleanup once. Reintroducing its ID creates a fresh input.

## Update behaviour

- The [browser runtime](../crates/perk-compiler/src/runtime.js) generates HTML for changed blocks and reconciles it with the live DOM. Compatible nodes get text, attribute and bound property updates. Keyed rows move in place. Incompatible nodes and changed `{#key}` subtrees are replaced.
- [Projected state](../crates/perk-compiler/src/drafts.rs) starts from a field on an imported Rust source, for example `let rows = $state(records.items)`. Rust and the browser use the same request's projection. Native screens continue to use native data sources.
- In `{#each rows as row (row.id)}`, bind a direct field such as `bind:value={row.title}`. Use a unique, stable key. On `reload("records")`, the server owns membership and order. Local fields that differ from the previous snapshot survive for matching IDs. Use `reload("records", { reset: true })` to discard drafts. Saving changes belongs to [P3](p3-forms-and-data.md).
- [Browser lifecycle](../crates/perk-compiler/src/lifecycle.js) loads on demand. Page hooks include `$effect`, `onMount`, `onDestroy` and `tick()`. Use `bind:this` for element references and an element action such as `use:track={row.id}` for subscriptions owned by a row.
- [Component props and snippets](components.md) cover typed declarations, callbacks, known-field spreads, local parameterised snippets and existing slots. The compiler expands snippets before Rust generation and erases TypeScript annotations. Callback functions stay in browser code.

## Cold visit measurements

The [budget check](../.github/scripts/browser-budget.py) fetches production assets from the compiled Rust examples with an empty tool path. It counts each URL once. Existing limits are unchanged.

| Fixture | P0 JS | P2 JS | P2 gzip | Inline JSON |
| --- | ---: | ---: | ---: | ---: |
| Counter | 10,070 B | 9,816 B | 3,738 B | 0 B |
| Hello | 10,934 B | 10,680 B | 3,912 B | 0 B |
| Client list | 13,106 B | 13,008 B | 5,153 B | 0 B |
| Account | 13,456 B | 13,358 B | 5,326 B | 123 B |
| Quantity | — | 13,137 B | 4,486 B | 54 B |
| Editor | — | 21,800 B | 8,187 B | 135 B |
| Article, login and receipt, each | 0 B for article and login | 0 B | 0 B | 0 B |

## Verification

The [Chromium test](../examples/test-pages/tests/editor.cjs) covers native DOM moves, the insertBefore fallback, cleanup, reinsertion, explicit resets and the initial HTML with scripts disabled. Node drives the test browser only. Set `CHROME_BIN` to the local Chrome or Chromium executable.

```sh
cargo test --workspace --locked
cargo build --locked -p test-pages -p hello -p account-demo
python3 .github/scripts/browser-budget.py target/debug
tools=$(mktemp -d)
npm install --prefix "$tools" --ignore-scripts --no-audit --no-fund playwright-core@1.66.0
NODE_PATH="$tools/node_modules" CHROME_BIN="${CHROME_BIN:-$(command -v google-chrome)}" node examples/test-pages/tests/editor.cjs
```
