---
title: Form actions
description: Handle POSTed HTML forms with an async Rust function, with origin and CSRF checks done for you and a 303 redirect on success.
section: Server
order: 401
---

A **form action** is an async Rust function registered on the `App`. An ordinary HTML form posts to it and follows the redirect. Add `use:enhance` to show feedback or refresh data without leaving the page. Both paths use the same action, origin checks and CSRF token.

## A complete example

The page posts to `/account/profile`:

```perk title=profile.perk
<script>
  import { account } from "$sources";
</script>

<title>Edit profile</title>

<DataSource source={account} load="server" let:data>
  <form method="post" action="/account/profile">
    <label>Display name <input name="name" value={feedback.name ? values.name : data.displayName} /></label>
    <span role="alert">{feedback.name}</span>
    <button>Save</button>
  </form>
</DataSource>
```

The action validates the input, calls the service, and redirects:

```rust
use perk::{Error, Form, Invalid, Outcome, Redirect};

type Ctx = perk::RequestContext<crate::AppState>;

pub async fn update_profile(ctx: Ctx, form: Form) -> Result<Outcome, Error> {
    let user = ctx.require_user()?;
    let name = form.get("name").unwrap_or("").trim();
    let len = name.chars().count();
    if len == 0 || len > 60 || name.chars().any(char::is_control) {
        return Ok(Outcome::Invalid(Invalid::field("name", "Display name must be 1 to 60 characters.")));
    }
    ctx.accounts_service.update_display_name(&user.id, name).await?;
    Ok(Outcome::Success(Redirect::to("/account")))
}
```

And the app registers it:

```rust
perk::App::new(generated::manifest(), state)
    .action("/account/profile", actions::update_profile)
    .action("/login", actions::login)
    .action("/logout", actions::logout)
```

## Registering an action

`App::action(path, f)` adds a `POST` route at `path`. The function takes the request context **by value** and the submitted form, and returns `Result<Redirect, Error>` or `Result<Outcome, Error>`. Use the latter when validation can fail or an enhanced save should keep the current page open.

The context is owned rather than borrowed so the future can be `'static`. It is a cheap `Arc` clone, and it dereferences to your `AppState` just as it does in resolvers.

An action path can be the same as a page path. In the demo, `GET /login` renders `login.perk` and `POST /login` runs `actions::login`.

## Reading fields with `Form`

`Form` holds the text fields and any uploaded files. Use `form.get(name)`, which returns `Option<&str>`, and `form.file(name)` for one file:

```rust
let name = form.get("name").unwrap_or("").trim();
```

Each text field holds one value. The hidden `_csrf` field is still present; ignore it. A `multipart/form-data` body may include files. The whole body, text and files together, is limited to `[server] upload_limit` ([Configuration](/docs/configuration/#server)), 8 MiB unless you raise it. `App::upload_limit` sets the same number and wins over the file. Anything that is not a URL-encoded form or a multipart body is a 400 before the action runs.

Return `Ok(Outcome::Invalid(Invalid::field("name", "required")))` to show the form again. The page that posted, read from `Referer`, renders with `feedback.name` and `values.name` in scope. A `Perk-Client: native` post gets `{errors, values}` as JSON instead.

## Redirecting with `Redirect::to`

On success, an action returns `Redirect::to(path)`. The framework sends:

```http
HTTP/1.1 303 See Other
location: /account
cache-control: no-store
set-cookie: perk_session=…; Path=/; HttpOnly; SameSite=Lax; Secure
```

`303 See Other` tells the browser to follow the redirect with a `GET`. That is the Post/Redirect/Get pattern: the visitor lands on an ordinary page, and pressing reload re-fetches that page instead of re-submitting the form. The `Set-Cookie` line is only present when the action changed the session, for example by calling `ctx.login(...)`.

The next page render calls its resolvers again, so it shows the new data. The acceptance test `saving_the_profile_updates_upstream_and_the_next_page` posts a new name and checks that the next `GET /account` contains `<h1>Hello, Alice L.</h1>`.

## The CSRF field is added for you

Every `<form method="post">` in a page template gets a hidden field as its first child:

```html
<form method="post" action="/account/profile"><input type="hidden" name="_csrf" value="9b1e…">
```

You never write this field. The compiler inserts it for any `form` whose `method` attribute is the literal `post` (any case):

- If the server renders the form, the Rust renderer writes the session's token into the HTML.
- If the browser renders the form, for example inside `{#if editing}`, the token comes from the [handoff payload](/docs/handoff-payload/#the-csrf-token).

Rendering the token calls `ctx.csrf_token()`, which creates an anonymous session if the visitor does not have one. That is why the demo's sign-in page sets a cookie before anyone has signed in. See [Sessions](/docs/sessions/).

> [!WARNING]
> Do not put a POST form on a [prerendered](/docs/prerendering/) page. The token would be generated once, at build time, for a session no visitor has, and every submission would be rejected as expired.

## What runs before your action

For every POST to a registered action path, in this order:

1. **Origin check.** If `Sec-Fetch-Site` is `cross-site`, or an `Origin` header is present and is not `http://` or `https://` followed by the request's `Host`, the response is `403`.
2. **CSRF check.** The `_csrf` field must match the token stored in the visitor's session, compared in constant time. If the field is missing, the session is missing, or the values differ, the response is `400` with "This form has expired. Reload the page and try again."
3. **Your action** runs with the context and the form.

Details and reasoning are in [Security](/docs/security/#csrf-protection).

## A phone client

A phone screen posts the same URL-encoded body to the same action. It sets `Perk-Client: native` and does not send `_csrf`. The framework then skips the origin check and the CSRF check, runs the action, and answers `200` with JSON instead of a `303`:

```json
{"redirect":"/account","token":"5f0c…e91a"}
```

`token` is `ctx.session_id()` after the action returns, so a sign-in action's `ctx.login(id)` is the id the phone stores. The response still sets the session cookie. Errors from this post are JSON, including `401` for `Error::Unauthorized`, with no redirect to the login path. A browser form that omits the header is unchanged. See [Native screens](/docs/native-screens/#the-same-session).

## Validation errors

To reject input, return `Error::BadRequest` with a message written for the visitor:

```rust
return Err(Error::BadRequest("Display name must be 1 to 60 characters.".into()));
```

The visitor sees a `400` page that shows your message (HTML-escaped) and a "Go back" link. To show the form again with the message beside the field and the visitor's input kept, return `Outcome::Invalid` instead.

Other errors map as usual. An `Error::Unauthorized` from an action, typically from `ctx.require_user()?`, redirects with `303` to the login path. Unlike page renders, the action redirect does not add `?next=`. See [Errors](/docs/errors/).

## Progressive enhancement

Add `use:enhance` to a same-origin POST form to receive the action result in the browser. A literal key such as `use:enhance="profile"` also refreshes the sources marked with that [dependency key](/docs/client-loading/#dependency-keys) after success. The browser keeps the normal submit button value and supports `enctype="multipart/form-data"` for file uploads.

```perk title=enhanced-profile.perk
<script>
  import { account } from "$sources";
  let saved = $state(account.displayName);
</script>

<p>Saved name: {saved}</p>
<DataSource source={account} load="server" depends="profile" let:data>
  <form method="post" action="/account/profile" use:enhance="profile">
    <label>Display name
      <input name="name" aria-describedby="name-error"
        value={feedback.name ? values.name : data.displayName} />
    </label>
    <span id="name-error" role="alert" data-perk-feedback="name">{feedback.name}</span>
    <button>Save</button>
    <button type="button" data-perk-cancel>Stop waiting</button>
    <span role="status" data-perk-status></span>
  </form>
</DataSource>

<style>
  form:not([aria-busy="true"]) [data-perk-cancel] { display: none; }
</style>
```

The saved name is [projected state](/docs/blocks-and-updates/#editing-server-records). It updates when the new account data arrives. The input stays editable during the request. Without JavaScript the same form follows the action's redirect or renders the submitted value and error in HTML.

| Action outcome | Enhanced behaviour |
| --- | --- |
| `Outcome::Success(Redirect::to("/account"))` | Stay here and refresh the selected sources. Plain forms and native clients use the supplied destination. A session cookie change forces navigation. |
| `Outcome::Invalid(Invalid::field("name", message))` | Keep the draft, mark invalid controls, focus the first invalid field and fill its feedback placeholder. |
| `Redirect` or `Outcome::Redirect` | Visit the same-origin destination. Use this for sign-in or sign-out. |
| Expired session | Clear the pending state and offer the configured sign-in link. |
| Connection lost or cancelled | Offer a GET to check the result. The server may already have saved the change. Perk never automatically sends the POST again. |

The form has `aria-busy="true"` while waiting. A button marked `data-perk-cancel` stops waiting. A later submission supersedes the previous response. Cancellation cannot undo a write that has reached the server.

The browser sends `Perk-Client: enhanced`. Listen for the bubbling `perk:result` event on the form. Its `detail` uses the `EnhancedResult` union generated by [perk types](/docs/cli/#perk-types). The server returns `success`, `redirect`, `failure`, `expired` or `error`. The browser adds `uncertain` when it cannot confirm the outcome.

## Sign-in and sign-out

Sign-in and sign-out are actions too. The demo's versions:

```rust
pub async fn login(ctx: Ctx, form: Form) -> Result<Redirect, Error> {
    match form.get("user") {
        Some(id @ ("alice" | "bob")) => {
            ctx.login(id);
            Ok(Redirect::to("/account"))
        }
        _ => Err(Error::BadRequest("Choose one of the demo accounts.".into())),
    }
}

pub async fn logout(ctx: Ctx, _form: Form) -> Result<Redirect, Error> {
    ctx.logout();
    Ok(Redirect::to("/"))
}
```

The demo accepts any seeded account without a password. A real app verifies a credential or completes an identity-provider flow before calling `ctx.login`. [Sessions](/docs/sessions/) covers what `login` and `logout` do to the cookie.
