---
title: Data sources
description: Name a piece of data, give it a typed view, and write one async resolver that serves both server rendering and the browser.
section: Data
order: 301
---

A data source is how a page gets data. It has three parts:

- a **name**, such as `account`, which pages import from `"$sources"`;
- a **view type**, a Rust struct that holds exactly the fields pages may see;
- a **resolver**, an async Rust function that produces the view for the current request.

Pages never call services, read the session, or touch the database directly. They name a source in a `<DataSource>` element and read fields of its view. The resolver is the one place where your code decides what data a request may have.

## Writing a source

Sources live in the `crate::sources` module of your app. The compiler hard-codes that path (see [Project structure](/docs/project-structure/)), so a source named `account` must be the function `crate::sources::account`.

Here is the `account` source from the reference app, `examples/account-demo/src/sources.rs`:

```rust
use perk::Error;
use serde::Serialize;

type Ctx = perk::RequestContext<crate::AppState>;

#[derive(Serialize)]
pub struct AccountView {
    pub display_name: String,
    /// No template reads this, so it never leaves the server.
    pub email: String,
}

pub async fn account(ctx: &Ctx) -> Result<AccountView, Error> {
    let user = ctx.require_user()?;
    let record = ctx.accounts_service.get(&user.id).await?;
    Ok(AccountView { display_name: record.display_name, email: record.email })
}
```

And a page that uses it:

```perk title=greeting.perk
<script>
  import { account } from "$sources";
</script>

<title>Your account</title>

<DataSource source={account} load="server" let:data>
  <h1>Hello, {data.displayName}</h1>
</DataSource>
```

`let:data` names the binding. If you leave it out, the binding is called `data` anyway.

## The resolver signature

A resolver takes the request context, and optionally an args struct:

```rust
pub async fn name(ctx: &RequestContext<AppState>) -> Result<View, Error>
pub async fn name(ctx: &RequestContext<AppState>, args: NameArgs) -> Result<View, Error>
```

| Part | Requirement |
| --- | --- |
| Name | Must match the name the page imports. A page can rename it on import, `import { account as me } from "$sources"`, and then writes `source={me}`; the compiler still calls `crate::sources::account`, and `__data.json` names it `account`. |
| Context | `&RequestContext<AppState>`: the session and your app state. |
| Args | Optional. A struct deriving `serde::Deserialize` that owns its data (`String`, not `&str`). See [Arguments](#arguments). |
| Return | `Result<View, perk::Error>`. The error decides the response; see [Errors](/docs/errors/). |
| View | A struct deriving `serde::Serialize`. Fields keep their Rust names; see [Field names](#field-names). |

The generated code calls your resolver through `perk::resolve`, which accepts either form. For the page above the compiler writes something close to:

```rust
let (src_account,) = ::perk::__private::try_join!(
    ::perk::resolve(crate::sources::account, "account", ctx, args_account(__input, &params))
)?;
```

If the function has neither shape, `rustc` reports that it "is not a Perk resolver", pointing at the call in the generated file.

## Arguments

A resolver that needs input takes an args struct:

```rust
use serde::Deserialize;

#[derive(Deserialize)]
pub struct CommentsArgs {
    pub slug: String,
    #[serde(default = "first_page")]
    pub page: u32,
    pub per: u32,
}

fn first_page() -> u32 {
    1
}

pub async fn comments(ctx: &Ctx, args: CommentsArgs) -> Result<CommentsView, Error> {
    // …
}
```

Its fields are filled from three places. Where two give the same name, the later one wins:

1. **The query string.** `/blog/notes/comments?page=2` sets `page`.
2. **The route's parameters.** On `blog/[slug]/comments.perk`, `slug` comes from the path. A query string cannot override it.
3. **The page's `args`.** The `<DataSource>` can pass its own values:

```perk title=comments.perk
<script>
  import { comments } from "$sources";
</script>

<DataSource source={comments} load="server" args={{ per: 2 }} let:data>
  <h2>Page {data.page} of {data.pageCount}</h2>
  {#each data.comments as c}<p>{c.authorName}: {c.text}</p>{/each}
</DataSource>
```

`args={{ … }}` holds `name: expression` entries, or a bare `name` as shorthand for `name: name`. An expression can read literals and the route's `[param]`s. With `load="client"` it can also read `$state`; see [Client loading](/docs/client-loading/#arguments-from-state). It cannot read data from another source or an `{#each}` item, because that data does not exist yet when this source loads. Two `<DataSource>`s for the same source must pass the same `args`. The compiler reports each of these mistakes.

All three places speak one format, the query string's. Values are text, and serde converts them as it would a form: `"2"` becomes `2u32`, `"true"` becomes `true`, and a missing key is `None` for an `Option` or the `#[serde(default)]` value. A value that does not fit, such as `?page=two`, is a `400` with the message ``invalid arguments for `comments`: …``. Other keys in the query string are ignored, so don't use `#[serde(deny_unknown_fields)]`. Keys starting with `__` are reserved and never reach a resolver.

A source that takes no args can still be used on any route. A source that takes args can be used on fixed and dynamic routes alike, as long as each page supplies the fields it needs.

## Reaching your app state

`RequestContext<S>` implements `Deref<Target = S>`. Whatever you put in your `AppState` is available as a field on `ctx`:

```rust
pub struct AppState {
    pub accounts_service: upstream::AccountsService,
}

// In a resolver:
let record = ctx.accounts_service.get(&user.id).await?;
```

This is where clients, connection pools and configuration belong. The state is created once in `App::new(manifest, state)` and shared behind an `Arc`, so it must be `Send + Sync`. Cloning a `RequestContext` is cheap; it is an `Arc` too.

## Checking who is asking

Most personal data should only be served to a signed-in user. Call `ctx.require_user()` first:

```rust
let user = ctx.require_user()?; // Result<User, Error>
```

`require_user` returns `Ok(User { id })` when the session has a user, and `Err(Error::Unauthorized)` when it does not. Using `?` passes that error out, and the framework turns it into the right response for where the source was used:

| Where the source ran | Response to `Error::Unauthorized` |
| --- | --- |
| Server render of a page | `303 See Other` to `/login?next=/the-page` |
| `GET {page}/__data.json` | `401` with `{"error":"Please sign in."}` |

If you only want to know whether someone is signed in, `ctx.user()` returns `Option<User>` without failing. Both calls mark the response as personalised, which changes its caching headers. [Sessions](/docs/sessions/) and [Caching](/docs/caching/) explain why.

> [!WARNING]
> Take user identity from the session, never from args. Args come from the URL, so anyone can set them. A resolver that reads `args.user_id` would serve whoever asks.

## Field names

Templates read JavaScript-style names: `data.displayName`. Views keep Rust names: `display_name`. Perk maps between them on both targets:

- The **Rust renderer** converts each field name to snake_case and reads the struct field: `data.displayName` becomes `v_data.display_name`.
- The **browser** gets JSON built from the fields the page reads, under the names the template uses. For each name, the serde key is looked up as written (`displayName`) and then in snake_case (`display_name`).

So write views with plain Rust fields, nested ones included:

```rust
#[derive(Serialize)]
pub struct ActivityView {
    pub items: Vec<ActivityItem>,
}

#[derive(Serialize)]
pub struct ActivityItem {
    pub description: String,
}
```

`#[serde(rename_all = "camelCase")]` is optional; a view that has it works the same. When a template reads a value whole, for example a handler that passes `data.owner` to a function, that value is sent whole and its object keys are converted to camelCase, so `owner.lastSeen` works in the browser too.

## What a view may contain

A template can only do a few things with a field, and each needs the Rust type to support it:

| Template use | Rust types that work |
| --- | --- |
| `{data.name}` or `value={data.name}` | `String`, `&str`, `bool`, all integer and float types, `Option<T>` of these (`None` renders as nothing), `Box<T>` |
| `{#each data.items as item}` | `Vec<T>` (anything whose reference iterates) |
| `{data.items.length}`, `{data.name.length}` | `Vec<T>`, slices, `String` (string length counts UTF-16 units, as in JavaScript) |
| `{data.owner.name}` | a nested struct field |

Anything else, such as a date type, fails in `rustc` with a missing `ToJs` implementation. Format it in the resolver and expose a `String`. Templates cannot call functions; [Expressions](/docs/expressions/) explains why.

## Keep views small and explicit

The view is your boundary. Upstream records often have fields the browser must never see. Build the view field by field from what you fetched, rather than putting upstream structs straight into it, so that a field added upstream later is not added to your page data without anyone noticing.

Perk adds a second boundary: only fields a template reads are ever serialized. In the demo, `AccountView` has an `email` that no template reads, so neither the HTML, the inline payload nor `__data.json` contains it; the acceptance tests check that `alice@example.com` never appears. That protects you from a field you forgot, but it moves the moment a template starts reading the field, so keep the view itself honest.

## One resolver, two paths

A page chooses how to load each source:

- `load="server"` calls the resolver while rendering the HTML. See [Server loading](/docs/server-loading/).
- `load="stream"` sends late sections in document order. See [ordered HTML streaming](/docs/server-loading/#ordered-html-streaming).
- `load="parallel"` sends independent sections as their results arrive. See [parallel streaming](/docs/server-loading/#parallel-streaming).
- `load="client"` renders a loading placeholder, and the browser fetches the data from the page's `__data.json`, which calls the same resolver with the same session and args. See [Client loading](/docs/client-loading/).

You write the resolver once. The authorization check, the upstream call and the shape of the view are identical on both paths. This is why the acceptance test can show that Alice and Bob each see only their own data through both the HTML and the endpoint.

## Typed remote operations

Perk 0.10 generates Rust types and browser functions from `src/operations.toml`. Use a source for initial HTML. Use an operation for a later query or command with a specific public result.

```toml
[query.viewer]
output = { name = "string" }

[query.digest]
output = { days = "u32" }

[command.save_digest]
input = { days = "u32" }
output = { days = "u32" }
```

Fields are required. Supported types are `string`, `bool`, `i32` and `u32`. Use lower-case identifiers. Omit `input` for a zero-argument operation. Implement each function in `src/operations.rs` and declare `pub mod operations` at the crate root. For instance, the query below reads a session preference.

```rust
use crate::generated::operations::digest;
use perk::{Error, RequestContext};

pub async fn digest(
    ctx: RequestContext<crate::AppState>,
    _: digest::Input,
) -> Result<digest::Output, Error> {
    ctx.require_user()?;
    let days = ctx.get("digest_days").and_then(|s| s.parse().ok()).unwrap_or(7);
    Ok(digest::Output { days })
}
```

The [account demo handlers](https://github.com/nicholas-johnson/perk/blob/main/examples/account-demo/src/operations.rs) implement both reads and writes. Wrap `perk::App::new(generated::manifest(), state)` with `generated::operations::register(...)` when building your app. Each handler checks permissions and returns a generated output struct containing only declared public fields. The server rejects unknown input fields.

Import by name in a page script. Generate the ambient declarations with [perk types](/docs/cli/#perk-types). The compiler includes client code only in pages importing operations.

```ts
import { viewer, digest, save_digest } from "$operations";

const [reader, settings] = await Promise.all([viewer(), digest()]);
const saved = await save_digest({ days: 3 });
```

In the demo, `viewer` and `digest` share a single JSON POST to `/_perk/query`. Queries issued together share a batch of up to 32, run in order and resolve or reject individually. Keep query handlers read-only. Commands go separately to `/_perk/command/<name>`. Both paths use the current session, same-origin checks, `application/json` and uncached responses.

The [notification settings page](https://github.com/nicholas-johnson/perk/blob/main/examples/account-demo/src/routes/notifications.perk) shows a tentative value during a save and restores the previous value if the request fails. A lost reply can still mean the server committed the change. Refresh the summary to check. The generated client never retries a write automatically.

## The data endpoint

Every route that loads at least one ordinary server or client source answers `GET {route}/__data.json`, in the spirit of SvelteKit. It is the page's backend-for-frontend: the browser runtime uses it for client loads and retries, and you can call it from tests or tools.

**URL.** The page's path plus `/__data.json`: `/account/__data.json`, `/blog/notes/__data.json`, and `/__data.json` for `/`. A route with no sources has no endpoint, so the path is a `404`.

**Request.**

| Part | Meaning |
| --- | --- |
| Path | The route's `[param]`s, exactly as for the page. |
| Query string | Args for the page's sources, layered as in [Arguments](#arguments). The browser sends the page's own query string plus any `$state` args. |
| `__only=a,b` | Run only these sources. Any source the selected view loads, server or client, may be named. Without it, the endpoint runs that view's `load="server"` sources. |
| `__client` | `web` (the default) uses the web page's projection. `native` uses the phone screen's. Any other value is `400`. A client the route has no view for is `400`. See [Native screens](/docs/native-screens/#one-resolver-one-projection-per-view). |
| Cookie or `Authorization: Bearer` | The session, exactly as for the page. A bearer token is how a phone screen authenticates. |

The page's own `args={{ … }}` values are added on the server, so the query string cannot change them. The page's sources run concurrently.

**Response.** `200` with `Content-Type: application/json`, in the same shape as the inline [handoff payload](/docs/handoff-payload/): one entry under `s` per source, holding only the fields the page's templates read, including its layouts and components.

```http
GET /account/__data.json?__only=activity HTTP/1.1
Cookie: perk_session=…

HTTP/1.1 200 OK
content-type: application/json
cache-control: private, no-store
vary: Cookie
server-timing: sources;dur=25.4, render;dur=0.1

{"s":{"activity":{"items":[{"description":"Signed in from a new browser"},…]}}}
```

Each `ActivityItem` also has an `account_id`. No template reads it, so it is not in the response. A list that the page only iterates or measures with `.length` is sent as a list of `null`s of the same length.

**Errors.** Always JSON, `{"error": "…"}`, with the error's public message, and `Cache-Control: no-store`. Never a redirect.

| Status | When |
| --- | --- |
| `400` | An arg does not deserialize (``invalid arguments for `comments`: …``), `__only` names a source the view does not load (``this page has no source `x` ``), `__client` is not `web` or `native`, the route has no view for that client, or a resolver returned `Error::BadRequest`. |
| `401` | A resolver returned `Error::Unauthorized`, usually from `require_user`. |
| `403` | The request carries `Sec-Fetch-Site: cross-site`, or a resolver returned `Error::Forbidden`. |
| `404` | The route has no sources, or a resolver returned `Error::NotFound`. |
| `500`, `502` | `Error::Internal` or `Error::Upstream`. The detail is logged on the server, not sent. |

**Headers.** A dynamic response is always `Cache-Control: private, no-store` with `Vary: Cookie`, whether or not the resolvers read the session, and carries `Server-Timing` with `sources` and `render` durations.

**Prerendered routes.** `app.build(dir)` writes `{route}/__data.json` next to `index.html` for each prerendered route that loads sources, and the router serves that file with `Cache-Control: public, max-age=300`. That file is the web view's shape. A request with `__only`, or with `__client=native`, still runs live, so a prerendered page's client sources keep working when the app is running.

## Structured arguments

In Perk 0.10, `args={{ filter: { page, tags: ["books", "maps"] }, per: 25 }}` passes a nested JSON value alongside a normal scalar. Annotate the Rust field with `#[serde(deserialize_with = "perk::structured")]` and derive `Deserialize` on the filter type. Client-side state changes send the updated value in the query string. Validate incoming values and keep sensitive data out of URLs.

## Limitations in v0.10

- Structured arguments are JSON-encoded in the URL. Keep values small and omit secrets.
- A page declares one set of `args` per source. Client sources can [reload with fresh values](/docs/client-loading/#dependency-keys).
- There is no built-in caching of resolver results across requests. Each page request calls each server source once.
- Sources handle reads. Use [form actions](/docs/form-actions/) for submissions or `App::command` for JSON writes.

See the [roadmap](/docs/roadmap/) for what is planned.
