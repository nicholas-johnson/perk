---
title: Template syntax
description: The complete reference for page markup, including text, expressions, attributes, if and each blocks, DataSource, and event handlers.
section: Core concepts
order: 202
---

The template is everything in a page that is not a `<script>` or `<style>`. It is HTML with a few additions. This page lists every construct the compiler understands. For what may go *inside* the braces, see [Expressions](/docs/expressions/).

## Text

Text is copied to the output exactly as written, including HTML entities. `&amp;`, `&nbsp;` and `&copy;` reach the browser unchanged.

A `{` always starts an expression. To show a literal brace, write the entity: `&#123;` for `{` and `&#125;` for `}`.

```perk title=text.perk
<p>Fish &amp; chips &mdash; &copy; 2026</p>
<p>Write &#123;name&#125; to interpolate.</p>
```

## Interpolation: `{expr}`

`{expr}` inserts the value of an expression as text. The value is always HTML-escaped: `&`, `<`, `>`, `"` and `'` become entities, in Rust and in the browser alike. Only `{@html}` can insert raw HTML, and it requires server-loaded data.

| Value | Renders as |
| --- | --- |
| String | The string, escaped |
| Number | JavaScript formatting: `3`, `0.5`, `1e+21`. `NaN` and `Infinity` fields render as empty text |
| `true` / `false` | `true` / `false` |
| `null`, `undefined`, Rust `None` | Nothing (empty text) |

```perk title=interpolation.perk
<script>
  import { account } from "$sources";
</script>

<DataSource source={account} load="server" let:data>
  <h1>Hello, {data.displayName}</h1>
  <p>Your name is {data.displayName.length} characters long.</p>
</DataSource>
```

Names you can read include `$state`, `$derived`, local constants, route parameters, the binding of an enclosing `<DataSource>`, and the item and index of an enclosing `{#each}`. Anything else is a compile error: `` `x` is not defined here ``.

## Local snippets and spreads

Declare a snippet before use in the same scope. Each call expands at compile time. Arguments follow the ordinary [expression rules](/docs/expressions/). Snippets can render server-only values with zero browser code.

```perk title=snippet.perk
<script lang="ts">
  const link: { href: string } = { href: "/docs" };
</script>
{#snippet line(label, price)}
  <p>{label} costs £{price}</p>
{/snippet}
{@render line("Pair", 2 * 12)}
<a {...link}>Guide</a>
```

A spread on HTML takes a literal object with known keys or a dedicated constant record declared earlier in the page script. You can switch between two such records, as in `<button {...(busy ? waiting : ready)}>Save</button>`. Rust selects the initial values. The browser updates them when state changes. Write events and styles explicitly. [Components](/docs/pages-and-routes/#components) require matching keys in conditional spreads. They also accept a field path spread and browser callback props. Use slots to pass markup between files.

### Changing attribute sets

In Perk 0.10, HTML branches can have different keys. In this example the button loses its title when it becomes disabled. The second button reads a local state object whose keys can change.

```perk title=attributes.perk
<script>
  let busy = $state(false);
  let attrs = $state({ title: "Details" });
</script>
<button onclick={() => { busy = !busy; attrs = busy ? { disabled: true } : { title: "Details" }; }}>Switch</button>
<button {...(busy ? {disabled: true} : {title: "Save"})}>Save</button>
<button {...attrs}>Details</button>
```

Bindings and explicit attributes win wherever written. Among spreads with known keys, later spreads win. A conditional reserves all keys in either branch. If a key is absent from the current branch it is removed. A single local state object spread fills remaining attributes. Missing keys and null values remove stale attributes.

The state object accepts string, number and boolean values for `title`, `role`, `placeholder`, `hidden`, `disabled`, `required`, `readonly`, `inert`, `tabindex`, `alt` and lowercase `aria-*` and `data-*` names using letters, digits and hyphens. Perk reserves `data-perk*`. Other dynamic keys are ignored. Keep events, styles and URLs explicit. Select individual resolver fields in a literal record to preserve projection boundaries.

## Elements

Write HTML elements as usual. Tag names starting with a lowercase letter are emitted as written.

- **Void elements** (`area`, `base`, `br`, `col`, `embed`, `hr`, `img`, `input`, `link`, `meta`, `source`, `track`, `wbr`) need no closing tag. `<br>` and `<br />` are equivalent.
- **Self-closing syntax on other elements** is accepted and produces an empty element: `<div />` renders `<div></div>`.
- **Every other element must be closed**, and closing tags must match: `` `</span>` does not match `<p>` `` is a compile error. The compiler does not apply HTML's implicit closing rules, so close your `<p>` and `<li>` tags.
- **Tags starting with an uppercase letter are components.** `<DataSource>` is built in. Any other name is a component you [import](/docs/pages-and-routes/#components). A capitalised tag with no matching import is `` unknown component `<Card>` ``.

## Attributes

| Form | Example | Output |
| --- | --- | --- |
| Bare | `<input disabled>` | `disabled` |
| Static, quoted | `class="card"` or `class='card'` | `class="card"` (as written, entities kept) |
| Static, unquoted | `width=40` | `width="40"` |
| Bound | `value={data.displayName}` | See boolean rules below |
| Bound, quoted | `value="{data.displayName}"` | Same as bound |
| Mixed | `class="card card-{kind}"` | Text and values joined, values escaped |
| Event handler | `onclick={() => open = true}` | See [Event attributes](#event-attributes) |

### Boolean rules for bound attributes

An attribute whose whole value is one expression follows these rules, identical in Rust and in the browser:

| Value | HTML boolean attribute | Any other attribute |
| --- | --- | --- |
| `true` | Bare attribute: `disabled` | `aria-pressed="true"` |
| `false` | Attribute omitted | `aria-pressed="false"` |
| `null`, `undefined` | Attribute omitted | Attribute omitted |
| Anything else | `name="escaped text"` | `name="escaped text"` |

An HTML boolean attribute is one the HTML specification defines as boolean: `disabled`, `checked`, `hidden`, `readonly`, `required`, `selected`, `open`, `async`, `defer`, `autofocus`, `autoplay`, `controls`, `loop`, `muted`, `multiple`, `novalidate`, `playsinline`, and the rest of that list. `aria-pressed`, `aria-expanded` and `data-*` are not in it, so a boolean becomes the string `"true"` or `"false"`.

This makes `disabled={busy}`, `checked={done}` and `hidden={!open}` work as you would expect, and `aria-pressed={on}` produces `aria-pressed="true"` or `aria-pressed="false"`.

In a **mixed** attribute, each expression is rendered as text, so `true` becomes the word `true` and `null` becomes nothing.

```perk title=attributes.perk
<script>
  let busy = $state(false);
  let size = $state("small");
</script>

<input type="checkbox" checked disabled={busy} />
<button class="btn btn-{size}" disabled={busy}>Save</button>
<button onclick={() => busy = !busy}>Toggle busy</button>
<button onclick={() => size = "large"}>Make it large</button>
```

`aria-pressed={on}` is `aria-pressed="true"` when `on` is true and `aria-pressed="false"` when it is false. You do not need a string in state, or two `{#if}` branches, to get those values.

Use `class:active={selected}` to toggle a class while keeping an existing `class` attribute. The shorthand `class:active` reads the variable `active`. Multiple class directives share one generated attribute. See [bindings and derived values](/docs/state-and-events/#derived-values-and-bindings) for two-way form controls.

## If blocks

```perk title=if.perk
<script>
  let step = $state(1);
</script>

{#if step === 1}
  <p>Choose a plan.</p>
{:else if step === 2}
  <p>Enter your details.</p>
{:else}
  <p>All done.</p>
{/if}

<button onclick={() => step = step + 1}>Next</button>
```

- Conditions use JavaScript truthiness: `""`, `0`, `NaN`, `null`, `undefined` and `false` are false; everything else is true, including `"0"`.
- `{:else if …}` can repeat; `{:else}` must come last.
- Every `{#if}` needs a matching `{/if}`.

If a condition reads `$state`, the whole `{#if}` becomes a block that the browser re-renders when that state changes. See [Blocks and updates](/docs/blocks-and-updates/).

## Each blocks

```perk title=each.perk
<script>
  import { activity } from "$sources";
</script>

<DataSource source={activity} load="server" let:feed>
  {#each feed.items as item, i}
    {@const position = i + 1}
    <p class:first={position === 1}>{position}. {item.description}</p>
  {:else}
    <p>No activity yet.</p>
  {/each}
</DataSource>
```

- The syntax is `{#each list as item}`, `{#each list as item, index}`, or `{#each list as item (item.id)}`. The index starts at 0. The key is how the browser finds the same row after an update, so a focused field inside it keeps its place.
- `list` is a field path such as `data.items` or `item.children`, or a `$state` array.
- On the server, a source field must be something you can iterate by reference, such as a `Vec<T>`. A `$state` array is a list of values.
- The optional `{:else}` runs when the list is empty. The item and index exist only in the row body.
- `{@const name = expression}` gives a read-only name to a calculation. It is visible to following siblings and their descendants within this branch. It can use the current row, surrounding data, state and previous constants.

## DataSource

`<DataSource>` loads data from a source in `crate::sources` and makes it available to its children.

```perk title=datasource.perk
<script>
  import { account, activity } from "$sources";
</script>

<DataSource source={account} load="server" let:user>
  <h1>Hello, {user.displayName}</h1>
</DataSource>

<DataSource source={activity} load="client">
  {#each data.items as item}
    <p>{item.description}</p>
  {/each}
</DataSource>
```

| Attribute | Required | Meaning |
| --- | --- | --- |
| `source={name}` | Yes | A source imported from `"$sources"` in the page script. |
| `load` | Yes | Choose when the source runs and how its result reaches the page. See the table below. |
| `let:name` | No | The name children use for the data. Defaults to `data`. |
| `args={{ page, per: 25 }}` | No | Pass [arguments](/docs/data-sources/#arguments) to the resolver. Web sources also support [nested filters and lists](/docs/data-sources/#structured-arguments). |
| `depends="profile settings"` | No | On server and client sources, declare space-separated [dependency keys](/docs/client-loading/#dependency-keys) for targeted refreshes. |
| `emptyWhen={data.items}` | No | Show the client source’s `<template slot="empty">` when this list is empty. |

| Loading mode | When to use it |
| --- | --- |
| [`load="server"`](/docs/server-loading/) | Render the main content in the first HTML response. |
| [`load="stream"`](/docs/server-loading/#ordered-html-streaming) | Send the first part of the page early, keeping later sections in document order. |
| [`load="parallel"`](/docs/server-loading/#parallel-streaming) | Send independent sections as they finish. Without JavaScript, results appear below the shell in completion order. |
| [`load="client"`](/docs/client-loading/) | Fetch data in the browser when the region appears, such as after a click. |

For streaming, use a request-rendered page, choose one streaming mode per page and give each deferred source a static `<template slot="failure">` with fallback content.

A `load="server"` source cannot be placed inside a region the browser renders (for example, inside `{#if}` on state), because that region may first appear long after the response has been sent. Use `load="client"` there.

The details are in [Data sources](/docs/data-sources/), [Loading on the server](/docs/server-loading/), and [Loading in the browser](/docs/client-loading/).

## Event attributes

An attribute whose name starts with `on` and has more letters after it is an event handler. Its value must be a single `{…}` containing JavaScript that evaluates to a function:

```perk title=events.perk partial
<button onclick={() => count = count + 1}>Add one</button>
<input oninput={(e) => query = e.target.value} />
<form onsubmit={confirmSubmit}>…</form>
```

- The event name is the rest of the attribute name, so write it in lowercase: `onclick`, `oninput`, `onkeydown`.
- The value can be any JavaScript. It runs only in the browser, so the expression-language limits do not apply.
- A quoted string like `onclick="doThing()"` is a compile error.

How handlers find state, page functions and server data is covered in [State and events](/docs/state-and-events/).

## Comments

HTML comments (`<!-- … -->`) are removed at compile time and never reach the browser. Use them freely for notes.

## Raw HTML: `{@html …}`

`{@html field}` writes a value without escaping it. Use it for HTML the server produced, such as rendered Markdown:

```perk title=post.perk
<script>
  import { post } from "$sources";
</script>

<DataSource source={post} load="server" let:data>
  <article>{@html data.body}</article>
</DataSource>
```

It takes one field of a server-loaded source, or of an `{#each}` item from one. Everything else is a compile error: `$state`, a route parameter (the visitor chooses the URL), a `load="client"` source, a literal, and any `{@html}` inside a region the browser re-renders. `null` and `undefined` write nothing.

Perk does not sanitise the HTML. Build it in a resolver from text you trust, such as files in your repository, and clean anything a user wrote. With the `markdown` feature, `perk::markdown::render(&text)` turns GitHub-flavoured Markdown into HTML with an `id` on every heading:

```toml
perk = { version = "0.19", features = ["markdown"] }
```

## The document head

A `<head>` block, or a bare `<title>`, adds to the document's head from anywhere in a page, layout or component; `<html lang="…" />` and `<body class="…" />` set those elements' attributes. See [The document head](/docs/pages-and-routes/#the-document-head).

For `bind:this`, `use:action` and `{#key}` blocks, see [Browser lifecycle](/docs/state-and-events/#browser-lifecycle).

## Browser promises

```perk title=promise.perk
<script>
  async function status() {
    return navigator.onLine ? "Online" : "Offline";
  }
</script>

{#await status()}
  <p>Connection status unavailable.</p>
{:then result}
  <p>{result}</p>
{:catch error}
  <p>{error.message}</p>
{/await}
```

Rust renders the pending content. It stays visible with scripts disabled. A named promise or function declared in the page script supplies the browser result. State read synchronously by the task triggers a fresh run when it changes. The browser ignores obsolete results and results that arrive after navigation.

Use a `{:then}` branch and an optional `{:catch}` branch. Each accepts a single identifier. Keep the block outside loops and conditionals. Use a server-loaded `DataSource` when the result must be available without JavaScript. Promise values render as escaped text and cannot supply `{@html}`.

## Not supported

These are compile errors or are not recognised in this release:

| Construct | Status |
| --- | --- |
| Arbitrary function and method calls in `{…}` | Use [portable helpers](/docs/expressions/#portable-helpers) or compute the value in a resolver |
| `<slot />` in a page | `<slot />` belongs in [`layout.perk`](/docs/pages-and-routes/#layouts) or a component |

A capitalised tag with no matching import fails:

```perk title=card.perk fail
<h1>Products</h1>
<Card title="Lamp" />
```

See the [roadmap](/docs/roadmap/) for what is planned.
