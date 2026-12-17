# P5. Add advanced capabilities on demand

[Roadmap](README.md) · [Previous milestone](p4-routing-and-navigation.md) · [Next milestone](developer-tools.md)

**Implemented in Perk 0.8.** The four examples below define the supported scope. Use matching compiler and runtime revisions. Applications that construct `perk::Page` by hand now set `stream: None` for buffered responses.

## 1. Ordered HTML streaming

The [activity page](../examples/streaming/src/routes/streaming.perk) sends its heading before a 500 ms resolver completes. Rust produces all the HTML. A late section waits for its turn in document order. The browser needs no replacement script. Ordinary `load="server"` stays buffered and concurrent.

### Proxy measurements

Local Chromium through Apache 2.4.67 mod_proxy_http on loopback, three fresh browser contexts per cell, medians. The heading is the first contentful paint. The list time is the first observation of a laid-out third item, sampled every 8 ms. Layout can precede actual paint. Bytes count decoded response bodies without headers. These measurements describe this fixture on this machine.

| Delivery | Heading with JS | List with JS | Heading without JS | List without JS | Requests with JS | HTML | JS | JSON |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Buffered Rust | 524 ms | 518 ms | 524 ms | 521 ms | 1 | 449 B | 0 B | 0 B |
| Client fetch | 16 ms | 525 ms | 16 ms | Absent | 5 | 512 B | 8,506 B | 80 B |
| Ordered Rust | 12 ms | 509 ms | 12 ms | 512 ms | 1 | 454 B | 0 B | 0 B |
| Ordered Rust with a buffering intermediary | 528 ms | 524 ms | 524 ms | 521 ms | 1 | 454 B | 0 B | 0 B |

With scripts off, the client-loaded fixture fetched only its HTML. For the last row a local test intermediary held the whole Apache response before forwarding any bytes. Check buffering at the production proxy before enabling streaming. The improvement here is an earlier heading. The resolver still takes half a second.

- [Access control](../examples/streaming/src/routes/protected.perk) runs in an ordinary server source before streaming begins. Resolve permissions, status, cookies and redirects up front.
- Deferred resolvers must be read-only. A late error keeps the committed status and renders the required static failure template. The [failure fixture](../examples/streaming/src/routes/failure.perk) displayed its fallback around 510 ms with scripts on, then completed the footer.
- The [response tests](../examples/streaming/tests/ordered.rs) drop a body while a resolver is pending and check the pending count returns to zero. Deferred data is excluded from the browser payload and data endpoint.
- The [streaming guide](../site/src/routes/docs/server-loading.md#ordered-html-streaming) lists restrictions. See the [P8 parallel streaming prototype](p8-assets-and-performance.md#parallel-streaming-prototype) for completion-order delivery.

## 2. Portable expression helpers

The [shipping page](../examples/test-pages/src/routes/shipping.perk) and [phone screen](../examples/test-pages/src/routes/shipping.native.perk) clamp a quantity against current stock with two-argument `Math.max` and `Math.min`. A local scalar list checks the shipping method with `includes`. Rust, the browser, Swift and Kotlin share test cases. Only the stock count enters the handoff and the two data projections. The shared runtime adds zero bytes. Locale-dependent formatting stays in Rust resolvers.

## 3. Component state and presentation

The [reading notes page](../examples/navigation/src/routes/components.perk) shares one draft between a bound editor and a switchable preview. `setContext` on a page or layout and `getContext` in a component connect at compile time. Each request initialises its own draft. [The tests](../examples/navigation/tests/routes.rs) check independent initial values.

| Isolated comparison | Measured cost |
| --- | --- |
| `$bindable()` and context versus direct input and output | Both 6,450 B cold JS |
| Two known components versus the equivalent conditional | Both 6,109 B cold JS |
| Static choice with `in:fade` and `in:fly` | 379 B CSS, 0 B JS |
| Complete notes example including layouts | 7,495 B JS, 773 B CSS, 26 B handoff |

The compiler accepts two imported alternatives, explicit parent state bindings and CSS entrances with reduced-motion support. See [the component guide](../site/src/routes/docs/pages-and-routes.md#sharing-component-state). The [P7 changes](p7-syntax-and-reactivity.md) add nested component choices and delayed removal for supported exit transitions. Runtime lookup and arbitrary transition functions remain outside this scope.

## 4. Typed remote operations

The [notification settings page](../examples/account-demo/src/routes/notifications.perk) renders the initial values in Rust. Refreshing the reader name and digest interval together sends one HTTP request for two queries. A save sends one command and uses its authoritative reply. The [browser test](../examples/account-demo/tests/profile.cjs) checks the optimistic value while a write is pending, rollback on rejection and recovery after the reply is lost. The draft survives rejection. Refresh reads the server state without retrying the write.

The [contract](../examples/account-demo/src/operations.toml) declares input and output fields. The compiler generates Rust structs, typed adapters, TypeScript declarations and browser code for named imports. The [handlers](../examples/account-demo/src/operations.rs) check the current session and explicitly construct the public result. [Router tests](../examples/account-demo/tests/acceptance.rs) verify that a read batch cannot dispatch a write and that two users see independent values. Only the importing page includes the client. Its entire entry and runtime total 9,499 B with a 74 B handoff.

Queries share a single POST in batches of up to 32 per microtask. Rust processes each batch in order. Writes are separate and never automatically replayed. Optimistic UI and rollback are explicit application decisions. The initial [operation API](../site/src/routes/docs/data-sources.md#typed-remote-operations) supports flat scalar records and browser clients.

## Reproduce the checks

Run at the repository root. Set `CHROME_BIN` to the Chromium or Chrome executable. The browser driver and the deliberate buffering layer are development tools. The application server runs with an empty executable search path.

```sh
cargo test --workspace --locked
cargo build --locked -p perk-cli -p streaming-demo -p test-pages -p navigation-demo -p account-demo -p hello
python3 .github/scripts/browser-budget.py target/debug
tools=$(mktemp -d)
npm install --prefix "$tools" --ignore-scripts --no-audit --no-fund playwright-core@1.66.0 typescript@5.9.3
export NODE_PATH="$tools/node_modules"
target/debug/perk types --operations -p account-demo > "$tools/operations.d.ts"
"$tools/node_modules/.bin/tsc" --strict --noEmit --target es2022 "$tools/operations.d.ts" examples/account-demo/tests/operations.ts
node examples/account-demo/tests/profile.cjs
node examples/navigation/tests/navigation.cjs
node examples/streaming/tests/benchmark.cjs
(cd crates/perk-cli/native/ios && swift test)
(cd crates/perk-cli/native/android && ./gradlew --no-daemon :core:test)
```

The [benchmark](../examples/streaming/tests/benchmark.cjs) defaults to macOS Apache paths. Set `HTTPD` and `HTTPD_MODULES` for another Apache installation. `HTTPD=off` runs the direct-server checks and the deliberate buffering test without Apache.
