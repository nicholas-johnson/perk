---
title: Expressions
description: The small expression language used inside template braces, why it is small, and what to do instead of calling a function.
section: Core concepts
order: 203
---

Everything inside `{…}` in a template, in an `{#if}` condition, in an `{#each}` list, or in a bound attribute is a **template expression**. Template expressions use a deliberately small language. This page lists all of it and explains the reason for the limits.

Event handlers (`onclick={…}`) are *not* template expressions. They are ordinary JavaScript; see [State and events](/docs/state-and-events/).

## Why the language is small

A template is rendered in two places. Rust renders it for the first response; the browser re-renders parts of it after state changes. The visitor must see **exactly the same text** either way. Otherwise the page would visibly change when JavaScript takes over, or a test against server HTML would pass while the browser showed something else.

So every template expression has to mean the same thing in Rust and in JavaScript. That is easy for reading a field or comparing two numbers. It is impossible in general for calling a function: `formatDate(x)` in the browser depends on the visitor's locale, time zone and JavaScript engine, and Rust cannot run it at all.

Perk draws the line at the operations it can guarantee. In Rust they are evaluated through `perk::js::Val`, which implements JavaScript's rules for truthiness, strict equality, relational comparison, `.length`, and number-to-string conversion. The browser evaluates the same expression natively. See [JS value semantics](/docs/js-value-semantics/) for the details.

## What you can write

| Kind | Examples |
| --- | --- |
| Names | `count`, `data`, `item`, `i` |
| Field reads | `data.displayName`, `item.author.name`, `item.author?.name` |
| Arithmetic | `price * quantity`, `total / 2`, `n % 2`, `a + b`, `a - b`, `-n`, `+text` |
| String concatenation | `"Hello " + name` |
| Nullish fallback | `item.author?.name ?? "Anonymous"` |
| Conditional | `count === 1 ? "item" : "items"` |
| Length | `data.items.length`, `data.displayName.length` |
| Strings | `"hello"`, `'hello'` (escapes `\n`, `\t`, `\"`, `\'`, `\\`) |
| Numbers | `0`, `42`, `3.5` |
| Literals | `true`, `false`, `null`, `undefined` |
| Not | `!editing` |
| Logic | `a && b`, `a \|\| b` |
| Equality | `step === 2`, `status !== "ok"` |
| Comparison | `count < 10`, `a <= b`, `a > b`, `a >= b` |
| Grouping | `(a \|\| b) && c` |

Multiplication, division and remainder bind more tightly than addition and subtraction. Unary `!`, `+` and `-` bind before arithmetic. Comparisons follow arithmetic, then strict equality, then `&&` and `||`. Group `??` with parentheses when mixing it with `&&` or `||`. The conditional operator `?:` binds last.

The names available include `$state` and `$derived` variables declared in the page script, local `{@const}` declarations, a component's props (the names its template reads), the `let:` binding of an enclosing `<DataSource>` (default `data`), and the item and index of an enclosing `{#each}`. An inner binding shadows an outer one with the same name. A prop passed as a path can be read by field. A prop that is a string or any other expression cannot.

```perk title=expressions.perk
<script>
  import { cart } from "$sources";
  let showDetails = $state(false);
</script>

<DataSource source={cart} load="server" let:data>
  {#if data.items.length === 0}
    <p>Your cart is empty.</p>
  {:else if data.items.length > 10 && !data.isWholesale}
    <p>That is a lot of items. Have you considered a wholesale account?</p>
  {:else}
    <p>{data.items.length} items, {data.totalLabel} in total.</p>
  {/if}
</DataSource>

<button onclick={() => showDetails = !showDetails}>Details</button>
{#if showDetails}
  <p>Prices include tax.</p>
{/if}
```

### Portable helpers

Perk 0.10 adds single-argument `Math.abs`, `Math.floor`, `Math.ceil`, `Math.round` and `Math.trunc`. The same expressions run in Rust, browser JavaScript, Swift and Kotlin. For example, `{Math.round(-1.5)}` gives `-1` because ties round towards positive infinity. Use `{Math.floor(-1.5)}` for `-2`.

Perk also supports two-argument `Math.min` and `Math.max` and one-argument `.includes()` on a local state array. Rust, browser JavaScript, Swift and Kotlin use the same operations. The browser only needs the stock field in this example.

```perk title=shipping.perk
<script>
  import { shipping } from "$sources";
  let requested = $state(12);
  let methods = $state(["pickup", "post"]);
  let method = $state("post");
</script>
<input type="number" bind:value={requested} />
<input bind:value={method} />
<DataSource source={shipping} load="server" let:data>
  <p>Quantity: {Math.max(1, Math.min(requested ?? 1, data.stock))}</p>
  <p>{methods.includes(method) ? "Available" : "Choose pickup or post"}</p>
</DataSource>
```

Membership compares scalar values with JavaScript SameValueZero semantics. A server list cannot be the receiver. Compute membership in the resolver if the list contains private records.

## What you cannot write

| Not supported | Do this instead |
| --- | --- |
| Calls: `format(x)`, `name.toUpperCase()` | Add a field to the view, computed in the resolver |
| Loose equality: `==`, `!=` | Use `===` and `!==` |
| Indexing: `items[0]`, `map[key]` | Expose `firstItem` on the view |
| Template literals, `typeof` | Concatenate strings with `+` or expose a type flag on the view |

Each of these is a compile error that points at the offending token. Here is the most common one:

```perk title=account.perk fail
<script>
  import { account } from "$sources";
</script>

<DataSource source={account} load="server" let:data>
  <h1>Joined {formatDate(data.joined)}</h1>
</DataSource>
```

And loose equality, which has its own hint:

```perk title=status.perk fail
<script>
  let status = $state("idle");
</script>

{#if status == "idle"}<p>Ready.</p>{/if}
```

## Compute values in the resolver

The fix for "I need a function here" is nearly always the same: compute the value once, in Rust, in the source's resolver, and expose it as a field on the view.

```rust title=src/sources.rs
#[derive(Serialize)]
pub struct AccountView {
    pub display_name: String,
    /// Already formatted for display, e.g. "March 2024".
    pub joined_label: String,
}

pub async fn account(ctx: &Ctx) -> Result<AccountView, Error> {
    let user = ctx.require_user()?;
    let record = ctx.accounts_service.get(&user.id).await?;
    Ok(AccountView {
        display_name: record.display_name,
        joined_label: format_month(record.joined),
    })
}
```

```perk title=account.perk
<script>
  import { account } from "$sources";
</script>

<DataSource source={account} load="server" let:data>
  <h1>Joined {data.joinedLabel}</h1>
</DataSource>
```

This is better than it might first appear. The formatting runs once per request, in one place, under your control, with one locale. The browser receives a ready-made string, and a test can assert on it.

## Gotchas

### Logical operators

`a || b` returns the first truthy value or the last value. `a && b` returns the first falsy value or the last value. Both short-circuit in Rust, the browser and native views.

```perk title=fallback.perk
<script>
  let name = $state("");
</script>

<p>{name || "Anonymous"}</p>
```

This renders `Anonymous`. Use `??` if you want to keep empty strings, zero and false. Use `!!(a || b)` for an explicit boolean.

### `.length` must come last

`.length` is recognised as the last segment of a path. It counts UTF-16 code units for strings, as the browser does, and elements for lists. On the Rust side it works on `String`, `&str`, `Vec<T>` and slices.

### Optional and nested data

If `address` is an `Option<Address>`, write `data.address?.city`. The Rust renderer borrows the field when present and returns `undefined` when the address is missing. Rust still checks that `Address` has a `city` field.

```perk title=delivery.perk
<script>
  import { order } from "$sources";
</script>

<DataSource source={order} load="server" let:data>
  <p>Destination {data.address?.city ?? "Collect in person"}</p>
  <p>Items {data.quantity ?? 1}</p>
  <p>Subtotal £{data.price * (data.quantity ?? 1)}</p>
</DataSource>
```

The fallback runs only for `null` or `undefined`. A quantity of zero stays zero. To replace any falsy value, use a conditional expression such as `name ? name : "Anonymous"`. A server-only calculation like this subtotal adds no browser JavaScript or handoff data.

### Comparisons follow JavaScript

`"10" < "9"` is true (strings compare character by character), `"10" > 9` is true (a string compared with a number is converted to a number), and any comparison involving `NaN` is false. These match the browser exactly because the Rust side implements the same algorithm.

### `undefined` means `null`

`undefined` is accepted as a literal and treated as `null`. Use `null` in new code; it says what you mean.

## Related

- [Template syntax](/docs/template-syntax/) for where expressions can appear.
- [Diagnostics](/docs/diagnostics/) for every compile error and its fix.
- [Data sources](/docs/data-sources/) for writing views and resolvers.
