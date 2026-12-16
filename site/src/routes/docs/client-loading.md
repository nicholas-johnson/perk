---
title: Client loading
description: How load="client" renders a placeholder, fetches the data from the page's __data.json, reloads when $state arguments change, and handles failure.
section: Data
order: 303
---

`load="client"` tells the compiler that a source's data does not belong in the first response. The server renders a loading placeholder, and the browser fetches the data afterwards from the page's `__data.json`. The resolver is the same one server loading uses; only the moment and the transport differ.

Use it for data that appears after an interaction, data from a slow service that should not hold up the page, or personal data on a page that is otherwise [prerendered](/docs/prerendering/).

## A client-loaded feed

This is the activity feed from the reference app, trimmed down:

```perk title=activity.perk
<script>
  import { activity } from "$sources";
  let showActivity = $state(false);
</script>

<title>Activity</title>

<button onclick={() => showActivity = true}>Show recent activity</button>
{#if showActivity}
  <DataSource source={activity} load="client" let:data>
    {#each data.items as item}
      <p>{item.description}</p>
    {/each}
  </DataSource>
{/if}
```

The resolver is ordinary:

```rust
pub async fn activity(ctx: &Ctx) -> Result<ActivityView, Error> {
    let user = ctx.require_user()?;
    let records = ctx.accounts_service.activity(&user.id).await?;
    Ok(ActivityView {
        items: records.into_iter().map(|r| ActivityItem { description: r.description }).collect(),
    })
}
```

Nothing is fetched when the page loads, because the `<DataSource>` sits inside `{#if showActivity}` and that starts out false. The first click renders the block, the block asks for `activity`, and the browser makes one request.

## The request

The runtime fetches from the page's own [data endpoint](/docs/data-sources/#the-data-endpoint), naming the source with `__only`:

```http
GET /account/__data.json?__only=activity HTTP/1.1
Cookie: perk_session=…
Accept: application/json
```

```http
HTTP/1.1 200 OK
content-type: application/json
cache-control: private, no-store
vary: Cookie

{"s":{"activity":{"items":[{"description":"Signed in from a new browser"},{"description":"Changed notification settings"},{"description":"Downloaded March invoice"}]}}}
```

The endpoint builds a `RequestContext` from the request's cookie, exactly as a page render does, and calls `crate::sources::activity`. The response holds only the fields the page's templates read: each item's `description`, and not the `account_id` the view also has.

The URL is the page's path plus `/__data.json`, then the page's own query string (minus keys starting with `__`), any [`$state` arguments](#arguments-from-state), and `__only`. Route parameters travel in the path, and the page's fixed `args` are added by the server, so the browser never sends them.

### The endpoint belongs to the page

Only the sources a page loads can be fetched through that page's endpoint. `GET /account/__data.json?__only=tasks` is a `400` if the account page has no `tasks` source, and a route that loads no sources has no endpoint at all. A source the page loads on the server is reachable too, but only with the fields the page's templates read, which the HTML already shows.

> [!IMPORTANT]
> Anyone who can send the request can call the endpoint, with any query string. The resolver is the access check: read the user from the session, and treat args as untrusted input.

## Arguments from state

A client source's `args` may read `$state`. The browser sends the current value, and loads the source again whenever it changes:

```perk title=pager.perk
<script>
  import { numbers } from "$sources";
  let page = $state(1);
</script>

<button onclick={() => page = page + 1}>Next</button>
<DataSource source={numbers} load="client" args={{ page }} let:data>
  <p>Page {data.page}: {#each data.numbers as n}{n} {/each}</p>
</DataSource>
```

Clicking **Next** re-renders the region, which requests `/pager/__data.json?page=2&__only=numbers`. Until the response arrives the region shows the loading placeholder. Each set of arguments is cached for the page, so going back to page 1 does not fetch again.

A `load="server"` source cannot read `$state` in its `args`: it loads once, before any state changes, and the compiler says so. On the server side, a missing argument for literal state takes its initial value. Send the current value explicitly for state seeded from a source.

## What the visitor sees

The browser provides default markup for loading and failure. You can customise these states and show an empty list message.

**Loading.** Before data arrives, the region contains:

```html
<p class="perk-loading" aria-busy="true">Loading…</p>
```

If the `<DataSource>` is in the server-rendered part of the page (not inside a state-dependent block), the Rust renderer writes this placeholder into the HTML, and the runtime starts the fetch as soon as the module runs.

**Ready.** The runtime renders the `<DataSource>` body with the fetched view bound to `data` (or whatever name you gave with `let:`).

**Failed.** If the request fails or returns a non-2xx status, the region shows:

```html
<div class="perk-error" role="alert">Couldn't load this. <button type="button" data-perk-retry="__only=activity">Retry</button></div>
```

Clicking Retry fetches the source again and shows the loading placeholder until it settles. If it fails again, the error and the Retry button come back.

During a retry, data that had already loaded stays on screen until the new response settles.

You can style these with the `perk-loading` and `perk-error` classes in your page's `<style>`. The runtime inserts those elements, so they have no `data-perk` and the selector needs [`:global`](/docs/styling/#a-rule-that-should-apply-everywhere). The demo dims the placeholder:

```css
:global(.perk-loading) { opacity: 0.6; }
```

## Custom source states

Place static HTML in direct child templates. Pair the empty template with a list path in `emptyWhen`. Rust writes the pending content into the initial page. The browser adds Retry after the failure message.

```perk title=activity-states.perk
<script>
  import { activity } from "$sources";
</script>
<DataSource source={activity} load="client" let:data emptyWhen={data.items}>
  <template slot="pending"><p>Loading activity…</p></template>
  <template slot="empty"><p>No activity yet.</p></template>
  <template slot="failure"><p>Activity unavailable.</p></template>
  {#each data.items as item}
    <p>{item.description}</p>
  {/each}
</DataSource>
```

## One fetch per source per page

The runtime keeps a per-page cache keyed by the request: the source name and its arguments. Once `activity` has loaded, every block that shows `activity` uses the cached data. Hiding and showing the region again does not fetch again. The cache lives as long as the page; a full navigation or reload starts empty.

A source loads again when its `$state` arguments change to uncached values or a visitor chooses Retry after a failure. To request fresh data with the current arguments, call `reload("activity")` in a click handler. The account demo uses this for **Refresh activity**.

## Dependency keys

Declare one or more space-separated keys on a source, such as `depends="profile settings"`. Call `reload("profile")` or use [an enhanced form](/docs/form-actions/#progressive-enhancement) with `use:enhance="profile"`. Perk requests each matching source with `__only`, leaves unrelated sources alone and ignores older responses. Use distinct keys and source names to avoid ambiguity. A matching dependency key takes precedence over a source name.

For a server source, render the value that needs to change through projected state such as `let saved = $state(account.displayName)`. Static HTML stays as rendered. The cache belongs to one page and is cleared on teardown.

## Cross-site requests are refused

Before running any resolver, the endpoint looks at the `Sec-Fetch-Site` header that browsers attach to every request. If it is `cross-site`, the endpoint returns `403` with `{"error":"You don't have access to this."}` and the resolver never runs, even when the request carries a valid session cookie.

The runtime always fetches with `credentials: "same-origin"`, so its own requests are `same-origin` and pass. Requests without the header (for example from `curl` or an older browser) are allowed and rely on the session alone. [Security](/docs/security/) explains how this fits with the rest of the defaults.

## Signed-out visitors

If the resolver calls `ctx.require_user()` and there is no user, the endpoint returns:

```http
HTTP/1.1 401 Unauthorized
content-type: application/json
cache-control: no-store

{"error":"Please sign in."}
```

There is no redirect. In the browser, the region shows the error message and the Retry button. If a session can expire while a page is open, put a sign-in link nearby, or load the data on the server so that the page itself redirects to sign-in.

## Rules and limits

- A client `<DataSource>` may appear anywhere, including inside state-dependent blocks.
- Inside a client region, everything is rendered by the browser. A `load="server"` `<DataSource>` cannot be nested in it; the compiler rejects that (see [Server loading](/docs/server-loading/#where-load-server-may-appear)).
- The client-loaded data is not in the handoff payload. The endpoint projects it the same way, to the fields the page's templates read.
- A client source's args can come from the route, the query string, the page's literals, and `$state`.
- Client loading needs JavaScript. Without it, the visitor sees the loading placeholder, so do not put the main content of a page behind `load="client"`.
