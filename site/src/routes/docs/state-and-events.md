---
title: State and events
description: Declaring $state, writing event handlers, how the compiler rewrites state access, and how events are delegated.
section: Core concepts
order: 204
---

Interactivity in Perk has two halves. **State** is a handful of named values declared in the page script. **Event handlers** are JavaScript functions attached with `on…` attributes. When a handler assigns to state, the parts of the template that read that state re-render in the browser.

When several controls change the same value, the **Flux pattern** gives each change a single path. A handler sends an action, a store updates its state, and the view reads that state. For a local counter the handler can update `$state` directly. For a device that also sends updates of its own, see [the native player example](/docs/perk-0-23/#the-flux-pattern).

## Declaring state

```perk title=counter.perk
<script>
  let count = $state(0);
  let step = $state(1);

  function reset() {
    count = 0;
  }
</script>

<p>Count: {count}</p>
<button onclick={() => count += step}>Add {step}</button>
<button onclick={() => step = step === 1 ? 10 : 1}>Toggle step size</button>
<button onclick={reset}>Reset</button>
```

The rules:

- Each declaration is `let name = $state(initial)` at the **top level** of the script, not inside a function or block. Declarations can share a line, span lines, and leave out semicolons; `let a = $state(0), b = $state(1);` declares two.
- Use `let`. `const x = $state(…)` and `var x = $state(…)` are compile errors, because state is reassigned.
- Start with a string, number, boolean, `null`, array or object literal. Arrays and objects may nest. An empty `$state()` means `null`. Web pages can also [start from a field on an imported server source](/docs/blocks-and-updates/#editing-server-records).
- A name or an expression is still rejected. The server renders the initial value, so it has to mean the same thing in Rust and JavaScript:

```perk title=todos.perk fail
<script>
  let todos = $state(items);
</script>

<p>Nothing to do.</p>
```

## Reading state in the template

State variables can be read in any template expression: `{count}`, `{#if open}`, `disabled={busy}`. On the server, they always have their initial value, so the first HTML shows `Count: 0`.

Any template node whose own expressions read state becomes a **block**. The browser re-renders exactly those blocks when the state they read changes. See [Blocks and updates](/docs/blocks-and-updates/).

State is per page load. It is not persisted, not shared between tabs, and not sent to the server. A reload starts from the initial values again.

## Derived values and bindings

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

Rust renders £12 on the first visit. Changing the quantity or checking the discount updates the total. The compiler expands pure `$derived` expressions into their consumers and tracks the underlying state. Updates to the same block are batched. There is no general JavaScript evaluator in the server.

Use a separate top-level `let` or `const` for each derived value. A derived expression can read state, literals and other derived values. Cycles, assignments and arbitrary calls are errors. Use `{@const}` inside a data source or loop to calculate a value from server data.

| Control | Binding | Browser value |
| --- | --- | --- |
| Text input or textarea | `bind:value={name}` | String |
| Number or range | `bind:value={quantity}` | Number, or `undefined` when cleared |
| Checkbox | `bind:checked={discount}` | Boolean |

Bind a writable state name or a direct field such as `row.title` in a keyed state list. The shorthand `bind:value` targets a state variable named `value`. The binding supplies the initial value and its own event handler. Avoid a second value or handler for the same event. A bound input with no other dynamic attributes updates in place, preserving partial numbers and text selection.

The TypeScript annotations above are erased during compilation. [Generate route and data types](/docs/cli/#perk-types) with `perk types`.

## Changing state

Assign to the variable as you would in plain JavaScript:

```js
count = count + 1;
count += 1;
count++;
open = !open;
query = event.target.value;
```

You can do this in a handler or in any function in the page script.

### What the compiler rewrites

State lives in a reactive object called `$s` in the generated module. The compiler rewrites every *read and write* of a state name, both in handlers and in the rest of the page script, to go through it:

| You write | Generated |
| --- | --- |
| `() => editing = !editing` | `() => $s.editing = !$s.editing` |
| `` `${count} items` `` | `` `${$s.count} items` `` |
| `save({ editing })` | `save({ editing: $s.editing })` |
| `form.editing` | unchanged (a property, not the variable) |
| `"editing"` | unchanged (inside a string) |

Assigning a new value to a property of `$s` schedules an update if the value actually changed (`Object.is`). Updates are batched in a microtask, so several assignments in one handler cause one re-render of each affected block.

The compiler uses Oxc to resolve names in scripts and event handlers. A function parameter or local variable can shadow a state name. In `items.map(count => count + 1)`, both occurrences of `count` belong to the callback. A later `count++` outside the callback still updates page state. Strings, regular expressions and property names keep their spelling.

## Event handlers

Any attribute named `on` plus an event name is a handler:

```perk title=search.perk
<script>
  let query = $state("");
</script>

<label>Search <input oninput={(e) => query = e.target.value} /></label>
{#if query}
  <p>You typed: {query}</p>
{/if}
```

- The value is a `{…}` containing JavaScript that **evaluates to a function**: an arrow function, a function expression, or the name of a function from the page script (`onclick={reset}`).
- The function is called with the DOM event as its argument and with `this` set to the element carrying the attribute.
- Use the lowercase DOM event name: `onclick`, `oninput`, `onchange`, `onsubmit`, `onkeydown`, `onfocus`, and so on. Any event type the browser dispatches works; there is no fixed list.
- Calling `event.preventDefault()` works as usual, for example in `onsubmit`.

Because handlers only run in the browser, they can use any JavaScript: method calls, `fetch`, ternaries, `console.log`. None of the [expression limits](/docs/expressions/) apply.

### What handlers can see

A handler can use:

- **State variables**, rewritten to `$s` as above.
- **Anything declared in the page script**: functions, constants, helper variables.
- **Template bindings around it**: the `<DataSource>` binding and, inside an `{#each}`, the item and index.

When a handler sits in a server-rendered part of the page and reads a server-loaded binding, the compiler adds exactly the fields it reads to the [handoff payload](/docs/handoff-payload/). For example `onclick={() => copy(data.displayName)}` sends `displayName` and nothing else.

A handler inside a `{#each}` that Rust renders can read the item and the index. Rust writes the fields that handler reads onto the element as `data-perk-row`. `item.id` stores `{ "item": { "id": … } }`. A bare `item` stores the whole value. The click merges that JSON into the handler's scope, so one shared function sees the row that was clicked. After a `$state` list re-renders, the browser passes the row in directly and the attribute is no longer how the handler finds it.

```perk title=activity.perk
<script>
  import { activity } from "$sources";
</script>

<DataSource source={activity} load="server">
  {#each data.items as item}
    <button onclick={() => alert(item.id)}>Details</button>
  {/each}
</DataSource>
```

Reactive regions can read the item and index too. Rust writes their projected fields next to each [block marker](/docs/handoff-payload/#loop-items-are-not-in-the-payload).

## How events are delegated

Perk does not attach a listener to each element. Rendered elements carry a `data-perk-on` attribute naming their handlers, for example `data-perk-on="click:h0"`. The runtime adds **one listener per event type** to `document`, in the capture phase, for each event type the page uses.

When an event fires, the listener walks from the event target up to the document. For every element whose `data-perk-on` lists that event type, it calls the handler. This has a few consequences:

- Handlers keep working after a block re-renders, because nothing was bound to the old elements.
- Non-bubbling events such as `focus` and `blur` still reach your handler, because the listener is in the capture phase.
- If both an element and one of its ancestors have a handler for the same event, both run, innermost first.
- `event.stopPropagation()` skips delegated handlers on ancestors. `event.preventDefault()` cancels the default action and still allows propagation.

## Page script code

Anything in `<script>` that is not a `$sources` import, a component import, or a `$state` line is copied into the page module, after the state object is created and before the runtime starts. It runs once per page load, in the browser only. Module scripts run after the document is parsed, so the DOM is available. A component's leftover script is copied the same way, once per page.

```perk title=clock.perk
<script>
  let now = $state("");

  function tick() {
    now = new Date().toLocaleTimeString();
  }
  onMount(() => {
    const timer = setInterval(tick, 1000);
    return () => clearInterval(timer);
  });
</script>

<p>Browser time: {now}</p>
```

Rust renders `now` as an empty string; the browser fills it in on the first tick. This is the right pattern for anything that depends on the visitor's machine, such as local time.

A page whose script contains only imports and state, and whose template has no blocks or handlers, ships no JavaScript at all.

`import Name from "$lib/….perk"` inlines a [component](/docs/pages-and-routes/#components). Other imports are not bundled or resolved. Keep page scripts self-contained for now.

## Browser lifecycle

Perk supplies `onMount`, `onDestroy`, `$effect` and `tick` as browser helpers. Use them directly, without an import. The compiler includes the lifecycle module only for pages that need it. The initial HTML still comes from Rust.

```perk title=editor.perk
<script>
  let draft = $state("");
  let field;

  onMount(() => field.focus());
  $effect(() => {
    const text = draft;
    const timer = setTimeout(() => localStorage.setItem("draft", text), 500);
    return () => clearTimeout(timer);
  });

  async function clearDraft() {
    draft = "";
    await tick();
    field.focus();
  }
</script>

<label>Draft <input bind:this={field} bind:value={draft} /></label>
<button onclick={clearDraft}>Clear</button>
```

- `bind:this` sets a writable variable to the DOM element when it appears and clears it to `null` when removed. Read it in a handler or after mount.
- `onMount(fn)` runs after refs are attached. A function returned synchronously from `fn` runs at teardown. Register independent cleanup with `onDestroy(fn)`.
- `$effect(fn)` tracks state read synchronously by `fn`. A batch of changes to those state keys runs the effect again after the DOM updates. A returned cleanup function runs before the next invocation and when the owner is destroyed.
- `await tick()` resumes after pending synchronous state updates have flushed. It does not wait for a network response.

### Browser modules

Use `useModule` in a page or layout script to load behaviour only where the corresponding HTML exists. The compiler includes the loader only on pages that use it.

```svelte
<script>
  useModule("./reader-comments.js", { when: "[data-comments]" });
</script>
```

Put the file in `public/reader-comments.js`. Relative module URLs resolve from the application root, including a deployment base path. A leading slash starts at the origin root. Use a trusted same-origin URL. Perk loads the file directly as an ES module by default. See [browser module assets](/docs/styling/#browser-module-assets) for optional bundling and Tailwind scanning.

```js
export function mount({ root, signal, navigate }) {
  const button = root.querySelector("button");
  button.hidden = false;
  button.addEventListener("click", () => navigate("/discussion/2"), { signal });
  return () => { button.hidden = true; };
}
```

- With `when`, Perk waits for the first matching element and passes it as `root`. A change to that match in the DOM ends the old mount. A new match starts a fresh one. Omit `when` to mount once with `document` as the root.
- Pass `signal` to event listeners and fetches. Perk aborts it before calling the optional cleanup function. An async `mount` may return a promise for cleanup. If the page leaves before it resolves, Perk runs the returned cleanup immediately on resolution.
- `navigate(href, options)` uses [managed navigation](/docs/pages-and-routes/#client-navigation) when enabled. Otherwise it performs a same-origin document visit and honours `replaceState`. A call from an aborted mount returns a promise resolving to `false`.

Page changes and `pagehide` end the mount. Restoration from the back-forward cache mounts again with a fresh signal. A cancelled visit leaves the current page active. An import already in flight can still evaluate after departure, so put subscriptions and DOM writes inside `mount`. Perk skips stale mounts. Use [onLayoutMount](/docs/pages-and-routes/#persistent-layouts-and-history) for work that should survive compatible page changes.

## Element actions and intentional resets

Use `use:name` for work owned by one element, such as a subscription for each row. Perk calls the action with the element and an optional argument. Return a cleanup function or an object with `update(value)` and `destroy()` methods. A keyed move keeps the action alive. Removing a row disposes that row's action and any effects registered synchronously inside it.

```perk title=reset.perk
<script>
  let revision = $state(0);

  function observe(node) {
    const observer = new ResizeObserver(() => console.log(node.clientWidth));
    observer.observe(node);
    return () => observer.disconnect();
  }
</script>

{#key revision}
  <input aria-label="Temporary note" use:observe />
{/key}
<button onclick={() => revision++}>Discard the note</button>
```

A `{#key}` block wraps its contents in a `display:contents` span. Changing the key replaces that subtree, clears uncontrolled input and runs cleanup for its old elements. Page script hooks remain active until page teardown. Use element actions when cleanup belongs to a conditional branch or a row.

## Related

- [Blocks and updates](/docs/blocks-and-updates/) for what re-renders and what does not.
- [The counter tutorial](/tutorials/counter/) for a guided build.
- [Runtime API](/docs/runtime-api/) for the browser runtime's internals.
