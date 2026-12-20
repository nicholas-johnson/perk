# P17.1 · Production readiness

[Roadmap](README.md) · Automated checks implemented · Manual assistive technology checks open

## Reproduce the audit

Run from the workspace root. The browser drivers use Playwright Core and Chromium as in [CI](../.github/workflows/pages.yml). The load test uses Node's built-in HTTP server, a local Apache proxy and the release binary. It creates synthetic records and a disposable session directory. No deployed credentials are needed.

```sh
cargo test --locked -p perk -p account-demo
cargo build --locked --release -p account-demo
node examples/account-demo/tests/readiness.cjs
cargo build --locked -p hello -p test-pages -p account-demo -p architecture-demo -p navigation-demo -p streaming-demo
python3 .github/scripts/browser-budget.py target/debug
node examples/account-demo/tests/profile.cjs
node examples/test-pages/tests/editor.cjs
# Use a temporary working directory for the deployment demo's session file.
(BIN="$PWD/target/debug"; export BIN; driver="$PWD/examples/architecture/tests/deployment.cjs"; cd "$(mktemp -d)" && node "$driver")
sh .github/scripts/macos.sh
```

Set `NODE_PATH` to the directory containing `playwright-core` and `CHROME_BIN` to the Chrome executable. The Apache defaults are `/usr/sbin/httpd` and `/usr/libexec/apache2` on macOS. Override `HTTPD` and `HTTPD_MODULES` for other installations. Linux CI runs the upstream assertions directly with `HTTPD=off node examples/account-demo/tests/readiness.cjs target/debug/account-demo`. Keep proxy measurements separate from that run.

## Account service and failure handling

The [client](../examples/account-demo/src/upstream.rs) uses the existing resolver and action interfaces. Leave `DEMO_ACCOUNTS_ADDR` unset for deterministic in-memory data. Set it to a loopback socket address for the HTTP demo. The [fixture](../examples/account-demo/tests/readiness.cjs) allocates its own port and sets this automatically.

The service accepts GET and PATCH at `/accounts/{id}` and GET at `/accounts/{id}/activity`. The client shares a connection pool, disables redirects and system proxies, limits JSON reads to 64 KiB and gives each request 500 ms. It rejects records for another identity. Plain HTTP and passwordless sign-in are for local synthetic data only.

## Proxy measurements

One local run on an Apple M1 Pro, macOS 15.8.4, Rust 1.100.0 release profile, Apache 2.4.67 event MPM and Node 24.14.1. Eight workers repeatedly requested the authenticated native account JSON through Apache. Each worker waited for the full response before starting another request. The healthy fixture added 20 ms per read. The table reports completed responses including expected errors. RSS samples cover the Rust process alone, taken at the endpoints and every 50 ms. Short runs and local scheduling limit comparisons.

| Upstream | HTTP | Requests | Responses/s | p95 ms | p99 ms | Peak sampled RSS KiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Healthy | 200 | 240 | 177 | 53.7 | 60.3 | 8,080 |
| Immediate 503 | 502 | 240 | 159 | 91.6 | 144.7 | 8,128 |
| Three-second delay | 502 | 16 | 14 | 575.9 | 575.9 | 8,032 |
| Healthy again | 200 | 80 | 151 | 64.9 | 75.2 | 8,016 |

All 16 deadline expirations closed the upstream response before completion. The fixture cancelled each pending timer. This measures upstream cancellation on timeout. It does not establish that arbitrary upstream writes can be rolled back. CI checks status, response privacy, cancellation and recovery without imposing machine-specific speed thresholds.

## Security and deployment checks

- [Account acceptance tests](../examples/account-demo/tests/acceptance.rs) verify session rotation, CSRF and Origin checks, logout revocation, rejection of Alice's form under Bob's cookie, private data responses and a cacheable public article without personalised data. The framework suite exercises multipart limits and session storage.
- The HTTP fixture checks malformed, oversized, wrong-account and failed responses. Private email addresses and upstream error details must stay out of the client response. The fixture also checks a profile write and activity read.
- [Chromium checks](../examples/account-demo/tests/profile.cjs) exercise plain and enhanced logout across tabs, then return through history as another user. Signed-in demo pages use BroadcastChannel to clear visible stale data. JavaScript-disabled clients rely on server checks on the next request. Browser notifications cannot revoke sessions themselves.
- The static test resolves the article stylesheet under `/preview`. The [deployment driver](../examples/architecture/tests/deployment.cjs) serves a static export at `/docs/`, checks service worker scope and cache cleanup, and tests plain redirects and 404s through Apache.

## Accessibility checks

Chromium follows Tab and Enter through the profile form, checks focus after validation and inspects the accessibility tree for the field description, assertive alert and polite status. The editor suite checks transition behaviour with reduced motion on and off. On macOS, Swift tests exercise the Hello key loop and field editor at 480 and 960 points in both appearances. See the [desktop keyboard sequence](p17-native-desktop.md#keyboard-acceptance-check).

Manual checks remain open. With VoiceOver on, verify the invalid field and save result are each announced once. Repeat the Todos keyboard sequence, checking task names, checked state and focus after deletion. Repeat with Reduce Motion enabled. On physical phones, check VoiceOver and TalkBack focus order, announcements and reduced motion before marking device acceptance complete. Automated accessibility tree assertions cannot confirm spoken output.
