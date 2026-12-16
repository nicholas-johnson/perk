# P0. Keep the runtime small and make the compiler scope-aware

[Roadmap](README.md) · [Next milestone](p1-svelte-syntax.md)

1. Record production JS bytes and handoff bytes separately in CI. Before the split, `perk routes` reports 0 B for the account demo's article and login, 14,940 B for its account page and 15,464 B for the hello example. These are uncompressed page module plus shared runtime, before browser caching.
2. Split optional features out of the shared runtime. Start with navigation and client loading. Generate imports from features the compiler sees. Count all imported modules once on a cold visit and report compressed sizes too.
3. Replace the script name scanner with a Rust-hosted JavaScript and TypeScript parser and lexical scope analysis. Preserve source locations for diagnostics, editor integration and safe state rewrites. Keep the expression checker separate from the script parser.

**Done when** a counter imports neither navigation nor client loading, shadowed variables work correctly, and the article and ordinary form still load no scripts. Run the compiled example server with Node unavailable. Keep the existing Rust and JavaScript comparison tests in development and CI.

## Completed work

- [x] Add a production fixture for a counter with no data sources. Record its baseline before splitting the runtime. Keep the [zero-script article test](../examples/account-demo/tests/acceptance.rs).
- [x] Separate the cost of route code, shared code, optional modules and embedded JSON in the [compiler report](../crates/perk-compiler/src/lib.rs). Count shared URLs once per visit. Fail a zero-byte fixture on any script and flag increases on interactive fixtures for review.
- [x] Extract navigation and loading from [runtime.js](../crates/perk-compiler/src/runtime.js). Test a counter, a data-only page, a navigation-only page and a page using both features.
- [x] Replace identifier rewriting in [script.rs](../crates/perk-compiler/src/script.rs). Cover nested scopes, destructuring, shorthand properties, template strings and regular expressions. Keep browser imports out of Rust render functions.

## Verification

Build the CLI from the checkout before measuring. Run each report in its example directory.

```sh
cargo build --locked -p perk-cli
(cd examples/account-demo && ../../target/debug/perk routes)
(cd examples/hello && ../../target/debug/perk routes)
cargo test --locked -p perk-compiler
cargo test --locked -p account-demo --test acceptance
```

## Measured results

| Fixture | Original JS | P0 JS | Gzip estimate | Inline JSON |
| --- | ---: | ---: | ---: | ---: |
| Test counter | 14,600 B | 10,070 B | 3,901 B | 0 B |
| Hello | 15,464 B | 10,934 B | 4,073 B | 0 B |
| Client list | 14,590 B | 13,106 B | 5,269 B | 0 B |
| Alice's account | 14,940 B | 13,456 B | 5,441 B | 123 B |
| Article and login, each | 0 B | 0 B | 0 B | 0 B |

The [budget check](../.github/scripts/browser-budget.py) launches compiled examples with an empty tool path, signs in to the account demo, and checks the actual responses. It counts each generated JS URL once per visit. The handoff depends on request data, so measure it in the rendered HTML. The CLI and HTTP check use different gzip implementations and can differ by a few bytes. Review any raw JS or handoff increase before changing a limit.

```sh
cargo build --locked -p test-pages -p hello -p account-demo
python3 .github/scripts/browser-budget.py target/debug
```

Oxc resolves JavaScript references and parses module imports at build time. Perk still handles its own declaration grammar, template expressions and literal initialisers. Inline TypeScript authoring stays in [P1](p1-svelte-syntax.md).
