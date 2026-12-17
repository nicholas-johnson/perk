# P3. Make forms and data refresh progressive

[Roadmap](README.md) · [Previous milestone](p2-reactivity-and-components.md) · [Next milestone](p4-routing-and-navigation.md)

**Complete.** The [profile page](../examples/account-demo/src/routes/account/profile.perk) and [native account screen](../examples/account-demo/src/routes/account.native.perk) post to one [Rust action](../examples/account-demo/src/actions.rs). The web form works with scripts disabled. The enhanced version updates the saved name while the activity feed remains in place.

## Authoring

- Use `<form method="post" use:enhance>` for browser feedback. Add a key with `use:enhance="profile"` to refresh the sources marked `depends="profile"` after success. A button can also call `reload("profile")`. Keys are page-local.
- Return `Outcome::Success(Redirect::to("/account"))` for a save that can stay on the enhanced page. Ordinary forms and native clients follow the supplied destination. Return a redirect for navigation. Changing the session cookie also forces navigation on success.
- Return `Outcome::Invalid(Invalid::field("name", message))` for field errors. Include `{feedback.name}` inside a `data-perk-feedback="name"` placeholder and use `values.name` for the submitted value on a failed HTML POST.
- Use `data-perk-status` for announcements and a `type="button"` with `data-perk-cancel` to stop waiting. Pending forms have `aria-busy="true"`. A later submission supersedes the previous response. Cancelling a request cannot roll back a committed write.
- Use static `<template slot="pending">`, `<template slot="empty">` and `<template slot="failure">` children on a client data source. Pair the empty template with `emptyWhen={data.items}`. Retry stays available on failure.

See [form actions](../site/src/routes/docs/form-actions.md#progressive-enhancement) and [client loading](../site/src/routes/docs/client-loading.md#dependency-keys) for examples. The [server](../crates/perk/src/enhanced.rs) negotiates JSON with `Perk-Client: enhanced` after the normal browser checks. The [form helper](../crates/perk-compiler/src/forms.js) emits `perk:result`. Generate its `EnhancedResult` type with `perk types`.

## Profile action test matrix

| Case | Plain form | Enhanced form | Native app |
| --- | --- | --- | --- |
| Valid edit | Follow the 303 | Refresh only the account | Read redirect and token |
| Invalid field | Redisplay submitted value and feedback | Preserve the draft and focus the invalid field | Display the field errors |
| Expired session | Existing CSRF and login handling | Clear pending state and offer sign-in | Existing 401 handling |
| Lost reply | Browser handles the failed navigation | Offer a GET to check the result | No automatic application retry |

The [router tests](../examples/account-demo/tests/acceptance.rs) count resolver calls. Two successful saves and their refreshes make two additional account reads and zero additional activity reads. The [Chromium test](../examples/account-demo/tests/profile.cjs) delays the first refresh until the second completes, loses a response after the write, cancels a request, signs out and signs in as another user. It also checks multipart data, submitter values, Retry and empty results.

The cache ends with the current page. Perk 0.9 adds [shared layout caches](navigation-history.md) and [browser promises](p7-syntax-and-reactivity.md#browser-promises). Response ordering protects the displayed result. Applications that need concurrent write conflict detection still need to enforce it in Rust.

## Production measurements

Oxc shortens local names and removes whitespace in Perk's shared modules at build time. Only enhanced routes import the 3,630 B forms module. An otherwise static page with bare `use:enhance` needs only its entry script and that module. The [budget check](../.github/scripts/browser-budget.py) starts Rust binaries with an empty tool path.

| Route | Cold JS | HTTP gzip estimate | Inline JSON |
| --- | ---: | ---: | ---: |
| Profile | 14,178 B | 6,381 B | 49 B |
| Account | 12,773 B | 5,272 B | 123 B |
| Counter | 6,884 B | 3,005 B | 0 B |
| Article, login and receipt | 0 B | 0 B | 0 B |

## Verification

Run from the workspace root with Chrome or Chromium installed. Node drives the browser tests only.

```sh
cargo test --workspace --locked
cargo build --locked -p test-pages -p hello -p account-demo
python3 .github/scripts/browser-budget.py target/debug
tools=$(mktemp -d)
npm install --prefix "$tools" --ignore-scripts --no-audit --no-fund playwright-core@1.66.0
export NODE_PATH="$tools/node_modules" CHROME_BIN="${CHROME_BIN:-$(command -v google-chrome)}"
node examples/account-demo/tests/profile.cjs
node examples/test-pages/tests/editor.cjs
(cd crates/perk-cli/native/ios && swift test)
(cd crates/perk-cli/native/android && ./gradlew --no-daemon :core:test)
```
