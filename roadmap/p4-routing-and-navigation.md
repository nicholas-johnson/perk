# P4. Improve routing and opt-in navigation

[Roadmap](README.md) · [Previous milestone](p3-forms-and-data.md) · [Next milestone](p5-advanced-features.md)

**Complete in Perk 0.8.** The [reading room](../examples/navigation) combines a Rust-rendered catalogue, opt-in navigation and native screens. Run `cargo run -p navigation-demo` and open [the desk](http://127.0.0.1:3020/). These changes follow the published 0.8.0 crates.

## File routing

| File under `src/routes` | Example path | Behaviour |
| --- | --- | --- |
| `(desk)/index.perk` | `/` | A group adds a layout without adding a path segment. |
| `(desk)/preview@.perk` | `/preview` | Reset all inherited layouts. |
| `(library)/book/new@(library).perk` | `/book/new` | Keep the root and library layouts. Drop the book layout. |
| `(library)/book/[id=int].perk` | `/book/42/` | A numeric parameter wins over a plain parameter. This page requires a slash. |
| `(library)/book/[slug].perk` | `/book/essays` | Accept one segment. |
| `(library)/book/[...rest].perk` | `/book/history/2026` | Capture the remaining segments. |
| `(library)/book/error.perk` | `/book/broken` | Show the nearest error page with the original status and public message. |

[Route discovery](../crates/perk-compiler/src/route.rs) checks collisions across groups and optional paths. The [Rust matcher](../crates/perk-config/src/routing.rs) compares segments from the left. Static segments take priority, followed by matched parameters, plain parameters, matched optional parameters, plain optional parameters and rest. Ties favour fewer omissions and then the lexically smaller pattern. At most eight optional parameters can appear on one path.

The built-in matchers are `int`, `alpha` and `uuid`. Values remain strings after percent decoding. [Native route vectors](../crates/perk-cli/native/vectors/routes.json) exercise Swift and Kotlin against the Rust reference. Web and native files with the same public pattern can live in different groups.

Set `export const trailingSlash = "always"`, `"never"` (default) or `"ignore"` in a page or layout module script. The Rust server preserves query strings on canonical redirects. Static hosts control their own directory redirects. Data URLs end in `/__data.json`.

Generated manifests include `trailing_slash` and `error_pages` on each Rust `Route`. Hand-written route literals need both fields. Keep the compiler and runtime on matching revisions.

## Browser navigation

[Navigation](../crates/perk-compiler/src/navigation.js) is opt-in via `export const navigate = true`. A managed visit replaces the full document tree and starts a fresh destination module. Layout instances and page-local subscriptions are disposed. Pages with additional scripts or incompatible policies, and destinations without opt-in, fall back to full visits. The follow-up [P10 implementation](navigation-history.md) adds opt-in persistent regions, snapshots and shallow routing.

[The API guide](../site/src/routes/docs/pages-and-routes.md#client-navigation) covers `goto`, `beforeNavigate`, `afterNavigate`, reactive `page.url` and `navigating`, and intent preloading. Preloads use same-origin GETs and the browser HTTP cache. No extra HTML cache survives a session change.

## Verification

The [router tests](../examples/navigation/tests/routes.rs) check HTML, static output, slash redirects, the native manifest and nested errors. The [Chromium test](../examples/navigation/tests/navigation.cjs) verifies the following cases.

- [x] Compare direct visits without scripts against client visits with different layouts, styles, titles, metadata and root attributes.
- [x] Return to the desk and verify one listener, keyboard focus, announcements and history scroll restoration.
- [x] Delay a visit, choose a different page and confirm the older request cannot commit.
- [x] Cancel a link and a Forward traversal while a draft is open.
- [x] Check that preloads carry the current session and issue only GET requests.
- [x] Follow a fragment and open a plain catalogue page using ordinary browser navigation.

At P4 the [browser budgets](../.github/scripts/browser-budget.py) measured 0 B of JS for the catalogue and new arrivals, 6,591 B for the navigation-only preview and 12,753 B for the interactive book. The shared navigation module accounts for 6,526 B on a cold visit. All pre-existing fixtures still ship zero navigation bytes.

```sh
cargo test --workspace --locked
cargo build --locked -p navigation-demo -p test-pages -p hello -p account-demo
python3 .github/scripts/browser-budget.py target/debug
tools=$(mktemp -d)
npm install --prefix "$tools" --ignore-scripts --no-audit --no-fund playwright-core@1.66.0
export NODE_PATH="$tools/node_modules" CHROME_BIN="${CHROME_BIN:-$(command -v google-chrome)}"
node examples/navigation/tests/navigation.cjs
(cd crates/perk-cli/native/ios && swift test)
(cd crates/perk-cli/native/android && ./gradlew --no-daemon :core:test)
```
