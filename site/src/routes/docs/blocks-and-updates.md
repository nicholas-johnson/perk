---
title: Blocks and updates
description: Which parts of a page become blocks, how the browser re-renders them, and how keyed lists preserve edits.
section: Core concepts
order: 205
---

A **block** is the unit of update in Perk. The compiler finds the smallest template nodes that can change after the page loads, Rust renders their initial HTML between comment markers, and the browser gets a function that re-renders each one. Everything outside a block is static HTML that the browser never touches.

Knowing what becomes a block helps you predict what re-renders, what the browser downloads, and where focus can be lost.

## What becomes a block

A node becomes a block if **its own expressions** read `$state`, or if it loads data in the browser:

| Node | Becomes a block when | What re-renders |
| --- | --- | --- |
| `{expr}` | The expression reads state | Just that text |
| An element | One of its bound or mixed attributes reads state | Eligible attributes update directly. Other elements use reconciliation |
| `{#if}` … `{/if}` | Any condition in the chain reads state | The whole `{#if}`/`{:else}` chain |
| `<DataSource load="client">` | Always | Its contents, when the data arrives |
| `{#each}` | The list is `$state` | The loop. A `(key)` keeps the focused control. |
| Text, static elements | Never | — |

"Its own expressions" matters. In `<p>Clicked {count} times</p>`, the `<p>` has no state-reading attributes, so it is not a block. Only the `{count}` text is.

```perk title=blocks.perk
<script>
  let open = $state(false);
  let count = $state(0);
</script>

<h1>Static heading</h1>
<p>Clicked {count} times</p>
<button aria-pressed={open} onclick={() => open = !open}>Toggle</button>
{#if open}
  <p>Open. The count is {count}.</p>
{/if}
<button onclick={() => count += 1}>Add one</button>
```

This page has four blocks:

1. `{count}` in the first paragraph, depending on `count`.
2. The first `<button>`, because `aria-pressed` reads `open`. Its handler does not make it a block; handlers never do.
3. The `{#if open}` chain, depending on `open`.
4. `{count}` inside the `{#if}`, a **nested** block depending on `count`.

The heading, the second button, and both `<p>` elements outside the `{#if}` are plain HTML. Expand "Generated JavaScript" under the sample to see one render function per block, each with its `deps`.

## Markers

Rust writes each block's initial HTML between a pair of comments:

```html
<p>Clicked <!--perk:b3-->0<!--/perk:b3--> times</p>
```

The `b3` key identifies the block's render function in the page module. When the page module starts, the runtime walks the document for these markers and *adopts* the existing HTML. There is no hydration pass: nothing is re-rendered on load, and the DOM Rust produced is the DOM the visitor keeps until something changes.

Blocks that the browser creates later (for example, the nested `{count}` after `{#if open}` first turns true) get runtime ids like `<!--perk:i7-->`.

> [!WARNING]
> Do not move, remove or insert nodes between markers from your own scripts. The runtime relies on the markers and the order of the nodes it manages.

## What happens on an update

1. A handler assigns to state, for example `$s.count = 1`.
2. The runtime records which state keys changed and schedules one update in a microtask. Further assignments before then join the same update.
3. For a direct keyed row edit it looks up the affected row. For a general update it finds the live blocks that depend on the changed state, in document order.
4. In Perk 0.10, the compiler can generate a direct update for text and simple attributes. The runtime changes the text node or sets or removes the attribute. The element and its child blocks stay mounted.
5. For structural changes, the runtime parses the new block HTML in a template, compares it with the live DOM, moves keyed rows and replaces incompatible nodes. When a parent rebuilds a child, the old child is skipped in the same update.

Event handlers inside a re-rendered block keep working without being re-attached, because events are delegated from `document` (see [State and events](/docs/state-and-events/)).

## Granularity and its costs

In `{#each rows as row, i (row.id)}`, use a direct `$state` array and a unique, stable key. Perk indexes the row objects, keys and DOM wrappers when the list mounts. Editing `row.title` or replacing `rows[i]` with a record carrying the same key runs just that row's template. Multiple writes to one row in a microtask share one render. The original index, event handlers and element actions follow the row.

Replacing the array, reordering it, inserting or deleting records, or changing a key requires comparing the list again. Missing or duplicate keys disable indexed updates. A compatible input keeps its DOM identity, focus and selection when its row moves. Removing that row runs its element cleanup. Inserting the same ID later creates a fresh row. Use `{#key version}` to [reset a subtree deliberately](/docs/state-and-events/).

## Editing server records

A web page can initialise state from a field of a source imported from `$sources`. Rust resolves the source once per render. The browser starts from the same projected fields in the handoff.

```perk title=edit-list.perk
<script>
  import { records } from "$sources";
  let rows = $state(records.items);
</script>
<button onclick={() => rows.reverse()}>Reverse</button>
<button onclick={() => reload("records")}>Refresh</button>
<button onclick={() => reload("records", { reset: true })}>Discard edits</button>
{#each rows as row (row.id)}
  <label>Title <input bind:value={row.title} /></label>
{/each}
```

Use a unique, stable field on the row as the key. Bind a different field directly on the row. The keyed wrapper uses `display: contents`, so take its presence into account in child selectors.

On refresh the server supplies the order and membership. Perk matches rows by ID and compares each local field with its previous server value. Edited fields stay local and untouched fields get fresh values. A scalar draft follows the same rule. Passing `{ reset: true }` discards local edits for this source. A reload does not save changes to the server.

## Client-loaded data blocks

A `<DataSource load="client">` is always a block, with no state dependencies. It re-renders when its data arrives.

- **If it is visible in the server HTML**, Rust renders a `<p class="perk-loading" aria-busy="true">Loading…</p>` placeholder, and the runtime starts fetching as soon as the page module starts.
- **If it is inside a state-dependent block**, nothing is fetched until that block first renders it. In the account demo, the activity feed is not requested until the visitor clicks "Show recent activity".
- The page caches results by source and arguments. Hiding and showing a block reuses the result. Call `reload("activity")` or refresh a [dependency key](/docs/client-loading/#dependency-keys) to fetch fresh data.
- If the request fails, the block shows a `.perk-error` message with a Retry button, and keeps showing any data it had before.

See [Loading in the browser](/docs/client-loading/) and [Styling](/docs/styling/) for the placeholder classes.

## Server data inside blocks

A block re-rendered by the browser cannot call a server-only resolver. So when a block reads a `load="server"` binding, the compiler serializes **only the fields it reads** into the [handoff payload](/docs/handoff-payload/), and the block's render function reads them from there.

For the same reason, a `load="server"` source may not appear *inside* a block. The block might first render long after the response was sent:

```perk title=late.perk fail
<script>
  import { account } from "$sources";
  let open = $state(false);
</script>

{#if open}
  <DataSource source={account} load="server">
    <p>{data.displayName}</p>
  </DataSource>
{/if}
```

Either load it outside the `{#if}` and read it inside, or switch to `load="client"`.

## Looking at the runtime

The shared runtime tracks state changes with a proxy, delegates events and adopts the server-rendered blocks. It updates block and handler records as the DOM changes. Client loading, lifecycle hooks, enhanced forms and navigation have separate browser modules that pages import as needed.

See [Runtime API](/docs/runtime-api/) for the details and [Generated code](/docs/generated-code/) for what a page module looks like.
