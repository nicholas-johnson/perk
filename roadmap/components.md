# Component props and snippets

[Roadmap](README.md) · [P2](p2-reactivity-and-components.md)

The compiler expands component templates and local snippets before generating Rust and browser code. A static fragment adds no JavaScript. Default and named slots continue to receive children in their parent scope.

## Props and callbacks

The [row button](../examples/test-pages/src/lib/RowButton.perk) declares its props explicitly.

```svelte
<script lang="ts">
  type Props = { title: string, onpick: () => void };
  let { title, onpick }: Props = $props();
</script>
{#snippet label(text)}<strong>{text}</strong>{/snippet}
<button type="button" data-pick={title} onclick={onpick}>{@render label(title)}</button>
```

Use it inside a loop where each row has a title and an ID.

```svelte
<RowButton {...row} onpick={() => choose(row.id)} />
```

The spread supplies the rendered field `title`. The callback is browser code. Only the row fields that its handler reads need to cross the boundary for that handler. A named callback such as `onpick={choose}` also works. Pass props to browser functions from inline handlers, since script functions are shared by component instances.

Use one top-level declaration with simple names and constant defaults, such as `let { title, count = 0 } = $props()`. The [Perk 0.10 compiler](p13-svelte-syntax.md) also accepts `let { title: heading, ...rest } = $props()`. Use `heading` locally and forward the remaining known keys with `{...rest}` on an element or component. TypeScript annotations are erased at build time. The compiler checks required names and unknown keys. A TypeScript checker is still needed for value types. Existing inferred props and ordinary event forwarding remain available.

## Attribute and prop spreads

HTML accepts literal objects and named constant records declared before the spread. A spread record is dedicated to the template.

```svelte
<script lang="ts">
  type Link = { href: string, title: string };
  const link: Link = { href: "/docs", title: "Guide" };
</script>
<a {...link}>Read</a>
```

Use `{...(busy ? waiting : ready)}` to choose between records or object literals with the same known keys. Rust renders the initial branch and the browser tracks reactive conditions. See [P7](p7-syntax-and-reactivity.md).

P13 allows different keys in HTML branches and accepts quoted `aria-*` and `data-*` names outside Perk’s reserved namespace. HTML can also spread a local state object for [selected attributes](p13-svelte-syntax.md#attribute-precedence-and-removal). Component spreads retain a known prop contract. Write event and style attributes explicitly. Components also accept one field path spread, such as `{...row}`. Its field names come from the component's rendered props. Explicit values override that path spread. Use `{title}` as shorthand for `title={title}`.

## Local snippets

Declare a snippet before use in the same template scope. Its parameters are distinct names, and arguments use the ordinary server-renderable expression language.

```svelte
{#snippet line(name, total)}
  <p>{name} costs £{total}</p>
{/snippet}
{@render line("Pair", 2 * 12)}
{@render line("Single", 12)}
```

Each use gets independent template block IDs. Snippets are local and nonrecursive. To supply markup to another component, use its slots.

Run `cargo test -p perk-compiler composition::` for coverage of typed spreads, callback isolation, nested component props, slots, SSR and invalid snippet calls.
