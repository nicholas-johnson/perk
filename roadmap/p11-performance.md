# P11 · Rendering performance

[Roadmap](README.md) · Released in Perk 0.10

## Direct DOM updates

Rust still renders the initial HTML. The compiler now emits direct updates for escaped text and eligible attributes such as `title`, `disabled`, `aria-pressed` and ordinary `data-*` attributes. Empty text can become visible and disappear again. Row values come from each live block's scope. Null removes an attribute and ARIA booleans keep their string values.

Direct updates leave child blocks, handlers, edits, focus and selection in place. The existing binding path manages live control properties. Structural blocks, mixed attributes and elements that require full rendering still use reconciliation. Plain pages gain no script.

### Measured cost

The [benchmark](../examples/test-pages/tests/patch-benchmark.cjs) loads the [compiled fixture](../examples/test-pages/src/routes/patch.perk) twice with the same Rust HTML and browser runtime. The control removes the two generated patch entries. The benchmark checks that the control creates two templates on an update and the optimized path creates none. Both preserve the same edited input and selection.

| Path | Browser task time | Sampled JS allocation | Gzip with shared runtime |
| --- | ---: | ---: | ---: |
| Reconciliation | 31 ms | 4,452,984 B | 2,935 B |
| Generated direct updates | 5 ms | 1,518,472 B | 2,965 B |

Local Chromium medians across five alternating runs with 100 warm-up changes and 2,000 measured changes. CDP samples include collected JS objects and exclude native DOM memory. Times include profiler overhead. The extra 30 compressed bytes measure the generated entries only. The shared runtime is included in both totals. Compared with the 0.9 release, the counter went from 6,836 to 6,713 raw bytes and from 2,983 to 3,074 gzip bytes. Existing raw script and handoff budgets remain in force.

## Parallel streaming

The [P8 prototype](p8-assets-and-performance.md#parallel-streaming-prototype) is stabilised for independent, self-contained HTML sections. See the [guide](../site/src/routes/docs/server-loading.md#parallel-streaming) and [example](../examples/streaming/src/routes/parallel.perk). The compiler checks slot placement, fragment boundaries and reserved markers. A conditional page with no active parallel sections skips the placement script.

The HTTP body owns all futures and polls only newly scheduled or woken work. Dropping it drops the remaining resolvers. A late failure renders the static fallback without changing the status or leaking error details. Streamed responses stay private and send a proxy buffering hint.

The placement helper costs 505 B raw and 323 B gzip. Late script delivery preserves a focused fragment. When the helper is blocked or scripting is disabled, results remain readable after the shell in arrival order. Choose ordered streaming for strict reading order without scripts.

| Apache and Chromium, three-run medians | Heading paint | Fast section | Slow list |
| --- | ---: | ---: | ---: |
| Parallel | 48 ms | 86 ms | 508 ms |
| Parallel with scripts disabled | 56 ms | 88 ms | 509 ms |
| Ordered | 36 ms | — | 507 ms |

The deliberately buffered control showed the fast section at 540 ms in one run. Verify your actual proxy configuration. A server hint cannot guarantee early delivery.

## Reproduce

Run from the repository root with Playwright Core available to Node and `CHROME_BIN` pointing to Chrome. Node drives tests only. The servers launch with an empty PATH. The stream harness defaults to macOS Apache paths. Set `HTTPD` and `HTTPD_MODULES` for another installation or `HTTPD=off` to test directly.

```sh
cargo test --workspace --locked
cargo build --locked -p test-pages -p streaming-demo -p hello -p navigation-demo -p account-demo
node examples/test-pages/tests/editor.cjs
node examples/test-pages/tests/patch-benchmark.cjs
node examples/streaming/tests/benchmark.cjs
python3 .github/scripts/browser-budget.py target/debug
```
