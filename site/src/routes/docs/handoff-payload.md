---
title: Handoff payload
description: How server-loaded data reaches browser-rendered blocks without a second fetch, and how the compiler decides exactly which fields to send.
section: Data
order: 304
---

The server renders the whole page, including the initial state of every interactive block. When one of those blocks later re-renders in the browser, it may need data the server loaded. The browser cannot call the resolver, and fetching the source again would cost a round trip and an extra upstream read. Instead, the server writes the data the browser will need into the page, in a JSON script tag called the **handoff payload**.

The compiler decides what goes into it, field by field, at build time. The payload is the web view's reads. A `.native.perk` screen has its own projection on `__data.json?__client=native`, and a field added for the phone does not enter this payload. See [Native screens](/docs/native-screens/#one-resolver-one-projection-per-view).

## An example

This is the account page from the reference app, reduced to the part that matters:

```perk title=account.perk
<script>
  import { account } from "$sources";
  let editing = $state(false);
</script>

<title>Your account</title>

<DataSource source={account} load="server" let:data>
  <h1>Hello, {data.displayName}</h1>
  <button onclick={() => editing = !editing}>Edit profile</button>

  {#if editing}
    <form method="post" action="/account/profile">
      <label>Display name <input name="name" value={data.displayName} /></label>
      <button>Save</button>
    </form>
  {/if}
</DataSource>
```

The `<h1>` is rendered only by the server, so it needs nothing from the payload. The `{#if editing}` block is different: when the visitor clicks "Edit profile", the browser renders the form, and the form's `value` reads `data.displayName`. So the server adds that one field to the page, just before the module script:

```html
<script type="application/json" id="perk-payload">{"csrf":"3f9c…","s":{"account":{"displayName":"Alice Liddell"}}}</script>
<script type="module" src="/_perk/assets/account.1a2b3c4d.js"></script>
```

When the browser module starts, it parses this once. The editor's block is rebuilt from `P.s["account"]`, and no request is made for `account`. The acceptance test checks both: the payload equals `{"displayName":"Alice Liddell"}`, and the upstream account service is read exactly once.

## How the compiler chooses fields

The compiler walks the template. For every block the browser may re-render, and for every event handler on a server-rendered element, it collects the names the block or handler reads from outside itself. Then it looks at what each name is bound to:

| The name is bound to | What happens |
| --- | --- |
| A `load="server"` `<DataSource>` | The field read on it is added to that source's projection. |
| A `load="client"` `<DataSource>` | Nothing. The browser fetches that view itself. |
| A `$state` variable, or a global such as `alert` | Nothing. |
| An item of a server-rendered `{#each}`, read by a handler | Written on the element as `data-perk-row`, not in this payload. |
| An item of a server-rendered `{#each}`, read by a browser block | Rust writes the projected fields beside that block’s marker. |

The projection follows the whole path the template reads, through nested fields and `{#each}` items. In an event handler, which is free JavaScript, it records the first field after the binding. For example:

| Read in a browser block or handler | Added to the payload |
| --- | --- |
| `data.displayName` | `displayName` |
| `data.owner.name` | `{"owner":{"name":…}}` |
| `{#each data.items as item}…{item.title}` | each item's `title` |
| `data.items.length` | `items` as a list of `null`s of the same length |
| `save(data.owner)` in a handler | the whole `owner` object |
| `data` on its own, e.g. `save(data)` | the whole view |

Projections from every block and handler on the page are merged per source. If any of them uses the whole view, the whole view is sent.

### How the projection is built

For each source the compiler emits a `perk::Shape` describing what is read, and the generated Rust serializes the view and keeps only those parts:

```rust
static BROWSER_account: ::perk::Shape =
    ::perk::Shape::Fields(&[("displayName", "display_name", ::perk::Shape::Whole)]);

s.insert("account".into(), ::perk::project(&to_value(&src_account)?, &BROWSER_account));
```

Each entry is the template's name, then the snake_case name to try if serde did not write the first. The payload uses the template's names, so views need no `#[serde(rename_all = "camelCase")]`. A value sent whole has its object keys converted to camelCase.

Prefer reading specific fields in handlers and browser blocks. A handler that passes `data` around sends everything the view holds.

> [!NOTE]
> The payload carries only what browser code reads. The page's [`__data.json`](/docs/data-sources/#the-data-endpoint) is projected the same way, but to every field any template on the page reads, including server-rendered ones, which the HTML already shows. A field no template reads is in neither. The view struct is still the real boundary; keep it to fields the browser may see. See [Data sources](/docs/data-sources/#keep-views-small-and-explicit).

## When there is no payload

The `#perk-payload` tag is only written when the page has a browser module and something needs handing off. A server-only receipt has no module and no payload. A simple counter initialised with `$state(0)` has a module but no payload. State seeded from a server source needs the projected fields in the payload.

## The CSRF token

If a `<form method="post">` sits inside a block the browser renders, the browser needs a CSRF token to put in the form's hidden `_csrf` field. The server adds the session's token to the payload as `csrf`, and the runtime reads it from there when it renders the form.

Forms the server renders get their token written directly into the HTML. Both paths use the same token from `ctx.csrf_token()`. See [Form actions](/docs/form-actions/) and [Security](/docs/security/#csrf-protection).

## Escaping

The payload is JSON inside an HTML `<script>` element. The HTML parser ends a script at the first `</script>`, whatever the JSON means, so a display name like `</script><img src=x onerror=alert(1)>` could otherwise break out of the tag.

`perk::js::html_safe_json` serializes the payload and then replaces five characters with JSON escapes:

| Character | Written as |
| --- | --- |
| `<` | `<` |
| `>` | `>` |
| `&` | `&` |
| U+2028 | ` ` |
| U+2029 | ` ` |

The result is still valid JSON that decodes to exactly the same strings, and it can never contain `</script>` or `<!--`. The tag also has `type="application/json"`, so the browser never executes it. The acceptance test `user_text_is_escaped_in_html_and_payload` saves exactly that display name and checks that the page contains only two `</script>` sequences: the payload's own and the module's.

## Loop items are not in the payload

The payload carries sources, not template variables. An item of a server-rendered `{#each}` exists only while the Rust renderer runs the loop. A handler that reads it does not put the row in this payload. Rust writes the fields that handler reads onto the element as `data-perk-row`, and the click merges them into the handler.

Each reactive region has its own scope. Rust writes a JSON comment with the projected row fields and any index the block reads immediately before its opening marker. Keep these comments intact. The browser adopts them on startup, including for a block whose initial branch is empty.

```perk title=activity.perk
<script>
  import { activity } from "$sources";
  let open = $state(false);
</script>

<DataSource source={activity} load="server" let:data>
  <ul>
    {#each data.items as item}
      {#if open}<li>{item.description}</li>{/if}
    {/each}
  </ul>
</DataSource>
```

Here every region receives just its own `item.description`. Any data sent to the browser is visible in the HTML, even if the block starts closed.

A `{#each}` over `$state` is rendered by the browser after the first paint, so a handler inside it can read the item from the list the browser already holds. The first paint still writes `data-perk-row` for that handler.

## What it costs

The payload adds bytes to the HTML, and the browser parses it once on start-up. With projection, that is usually a few dozen bytes per source. Use your browser's view-source to see the exact payload a page sends, or read the generated Rust (see [Generated code](/docs/generated-code/)).
