---
title: What’s new in Perk 0.24
description: Keep a page mounted and react to links, Back and Forward through page.route.
section: Start here
order: 102
---

Perk 0.24 adds [reactive routes](/docs/pages-and-routes/#reactive-routes) to web pages. Declare the paths a page can display with `page.routes`. Following a matching link updates browser history and `page.route` without fetching HTML. An effect can use the new parameters to load just the data it needs.

## Select a message

Save this page as `src/routes/mail/[id=int].perk`. The file route handles a direct visit or refresh. The script handles changes between message IDs while the page is open.

```perk title=src/routes/mail/[id=int].perk
<script context="module">
  export const navigate = true;
</script>
<script>
  page.routes({ message: "/mail/[id=int]" });
  let selected = $state("");
  $effect(() => {
    selected = page.route.params.id;
  });
</script>
<a href="/mail/1">First</a>
<a href="/mail/2">Second</a>
<p>Selected message {selected}</p>
<input aria-label="Draft" />
```

Open `/mail/1`, type a draft, then select **Second**. The URL and the selected ID change together. Back and Forward restore the selection. The same input stays mounted, so its text survives each visit.

An effect that only reads `page.route` runs when the path changes. Read `page.url` to follow a query or fragment too. If the effect starts a request, register its cleanup with `onDestroy` so switching messages can cancel the previous request.

## Try it in the browser

Run `cargo run -p navigation-demo` from the Perk repository and open `http://127.0.0.1:3020/mail/1`. In the browser’s Network panel, clear the log and follow **Second**, **Third**, then Back. The [demo](https://github.com/nicholas-johnson/perk/tree/v0.24.0/examples/navigation) handles these visits locally. Selecting **Recent** changes the query without changing the message. **Blocked** shows a navigation guard cancelling a visit.

## Upgrade from 0.23

```sh
cargo install perk-cli --version '=0.24.0' --locked
```

Set `perk` and `perk-compiler` to `"0.24"` together. Update any direct dependencies on `perk-config`, `perk-markdown` and `perk-test` to the same line. Run `cargo check` and `perk check`, then rebuild your server and browser assets together. See the [upgrade guide](/docs/compatibility/) for other versions.

Existing pages need no changes. Enable client navigation and call `page.routes` only on pages that can render the declared paths. Other destinations keep their existing navigation behaviour.
