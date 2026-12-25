# Perk Test

The `perk-test` Rust crate owns the runner, YAML schema, CLI starter scenario,
browser harness and MCP server. The `perk` CLI uses the same public API.

## From Rust

Pass the application directory, Cargo package name and target directory to
`Runner::new`. These paths can be absolute or relative to your working directory.
For example, in this workspace you can run the Hello suite and read its report.

```rust
use perk_test::Runner;

fn main() -> std::io::Result<()> {
    let app = Runner::new("examples/hello", "hello", "target")?;
    let status = app.test()?.arg("--coverage").status()?;
    assert!(status.success());
    let report = app.coverage()?.args(["--uncovered", "--json"]).output()?;
    assert!(report.status.success());
    println!("{}", String::from_utf8_lossy(&report.stdout));
    Ok(())
}
```

The methods `test()`, `browser()` and `coverage()` return `std::process::Command`.
They prepare the embedded tools on first use. You control process startup,
environment and output capture. Use `results_dir()` to find artifacts.
`perk_test::SCHEMA` and `perk_test::STARTER_TEST` are available without Node.js.

## From the CLI

From an app directory, run `perk test install` once to install Chromium, then
`perk test`. Node 22 or newer, npm and Cargo are needed on the test machine.
The CLI installs pinned tools in Cargo's target directory on first use.
There is no Node dependency in the application process.

From this repository's root, build with `cargo build -p perk-cli` and try
the Hello app.

```sh
target/debug/perk test -p hello --coverage
target/debug/perk coverage -p hello --uncovered --json
target/debug/perk test -p hello --ui
target/debug/perk test -p hello snapshot /
```

To target a running app, pass `--url http://127.0.0.1:3010`. Otherwise the
runner builds the selected binary, starts it with `serve 127.0.0.1:0` and
reads the loopback URL it prints. Each browser test has a fresh browser
context. The server and its backing data are shared throughout the suite.
Use disposable data for tests that change application state.

## Writing tests

Place Playwright specs under `tests/browser`. Import the extended fixture
from `perk-test`. For example, in `counter.spec.ts` you can write

```ts
import { test, expect } from "perk-test";

test("Increasing the count is local", async ({ page, perk }) => {
  await page.goto("/");
  await perk.startTracking();
  await page.getByRole("button", { name: "Increase" }).click();
  await expect(page.locator("#count")).toHaveText("1");
  await perk.expectNoRequests();
  await perk.expectNoPageReload();
  await perk.expectNoErrors();
});
```

YAML tests use the suffix `.test.yaml` or `.test.yml`. Perk validates them
against [the schema](runner/schema.json) before launching a browser. Text and
accessible names use exact matching. Each step has one operation.

```yaml
name: Count twice
steps:
  - goto: /
  - fill: { label: "What should I call you?", value: Nick }
  - expect: { heading: "Hello, Nick." }
  - click: { button: Increase }
  - click: { role: button, name: Increase }
  - expect: { selector: "#count", text: "2" }
  - expect: { button: Reset, enabled: true }
```

Use `perk test validate` to check all YAML tests. To convert a file, run
`perk test convert tests/browser/counter.test.yaml --to typescript` and save
stdout in a spec. Converted tests use the same `perk.step` helper as YAML.
Keep just one copy in the discovery directory to run the scenario once.

For sign-in, put the real login steps in `tests/fixtures/alice.yaml` and
use `fixtures: { user: alice }` or `await perk.loginAs("alice")`. See
`examples/account-demo`. A fixture can also set a viewport and clock time.
Mock paths are matched against the URL origin and pathname. Action mocks
intercept POST requests only. For example, add these fields beside `steps`.

```yaml
fixtures:
  viewport: { width: 390, height: 760 }
  time: "2026-01-01T09:00:00Z"
mock:
  actions:
    /account/profile: { status: 503, delay: 100 }
  requests:
    /api/activity: { json: { items: [] } }
```

Use `--filter <regex>`, `--failed`, `--watch`, `--headed`, `--debug`,
`--mode no-js`, `--browser firefox`, `--list` or `--json` with `perk test`.
Use `perk test install --browser firefox` to install a second browser.
For visual checks, use a step like `- screenshot: home.png` and review the
reference image before keeping it. Update baselines with `--update-snapshots`.

## Inspecting a session

Run `perk test --ui` to open the inspector. Play a YAML scenario or step
through it. Click a preview element to select it, then click, fill or assert
against it. The command field takes one YAML step. Use Record to start a new
scenario at the current URL and save it as YAML or TypeScript. Recordings
contain literal input values. Use test accounts and avoid real secrets.

For an MCP client, start `perk test mcp` over stdio with the app as its
working directory. Use `perk_open` with `{"path":"/"}`, `perk_snapshot`,
`perk_test_record`, `perk_click` with `{"button":"Increase"}`, then
`perk_expect` with `{"selector":"#count","text":"1"}`. Save with
`perk_test_save` and `{"name":"increase","format":"yaml"}`. This creates
a new file and refuses to overwrite existing tests.

## Coverage

`perk test --coverage` requests a debug build with compiler probes.
Use a managed server for coverage. `perk coverage` reads the last report.
Use `--json` for per-test hits or `--open` for HTML. Files live in
`target/perk-test/results/<package>/coverage`. A hit means the renderer or
handler ran. It does not establish that the test verified the result.

Optional defaults in `perk.toml` can enable coverage and fail a run when a
category misses its threshold.

```toml
[test]
browser = "chromium"
timeout = 5000
headless = true
trace = "retain-on-failure"
screenshot = "only-on-failure"

[test.coverage]
enabled = true
routes = 100
handlers = 75
branches = 80
```

## Developing the runner

From `crates/perk-test/runner`, run `npm ci --ignore-scripts`, then `node --test steps.test.cjs`.
Build Hello and the CLI, then run `node smoke.cjs ../../../target/debug/perk`
to exercise a real MCP connection, recording and the headless inspector.
Use `node managed.cjs ../../../target/debug/perk` to check runtime inspection
on three apps and `node integration.cjs ../../../target/debug/perk` to test a
disposable project against a local server.
Regenerate the schema with `node schema-source.cjs > schema.json`.

## Using a shell session

```sh
perk browser open /
perk browser record
perk browser click --role button --name Increase
perk browser expect '#count' --text 1
perk browser save counter-from-shell
perk browser close
```

The page persists between commands in the same app. Snapshots include references
such as `e3` for named controls. A command like `perk browser click e3` records
the control's role and name. The session closes after 15 minutes of inactivity.
`perk browser screenshot` prints the image path. `perk browser network --json`
returns recent responses. The session log lives in the package's results directory.

## Running shared scenarios

Put portable YAML in `tests/shared` and native-only YAML in `tests/native`.
The browser suite also includes the shared directory. Install the app on a
simulator or emulator with `perk native run` before testing. The native runner
requires Maestro on PATH or a path to its CLI in `MAESTRO_BIN`. It reads
`native.id` from `perk.toml`. Select a test device explicitly.

```sh
perk test --platform ios --device "$SIMULATOR_UDID"
perk test --platform android --device emulator-5554 --timeout 120000
perk coverage --platform android --json
```

The portable steps include launch (`goto: /`), click, fill, key press and
visibility and enabled-state assertions. Native selectors use accessible text
or a test ID. Use `native.ios` and `native.android` to map differences in
accessible names as in `examples/hello/tests/shared/greeting.test.yaml`.
In a shared assertion, `testId` and `text` must match the same element.
For a field known to start empty, use `fill: { label: Name, value: Ada, nativeErase: 0 }`
to skip Maestro's erase step. A positive count sends that many backspaces
before typing. Omitting the count retains the 1,000 character default. The
browser always replaces the entire value.
Use `--timeout` in milliseconds for slower emulators. Native reports count launches, interactions and assertions completed in
the selected scenarios from Maestro's command records. Browser reports
measure application code paths against the compiler manifest.

## Interpreting reports

The browser report counts per-route component renders, both loop cases,
explicit pending and failure views, event handlers, explicit conditional
arms and top-level state slots written. Source counts refer to resolver names
and action counts to registered server paths across the app. A mocked HTTP
response does not execute a server action. The test server log records
names without form fields or request bodies. Use `perk.expectSourceCalls`
on a managed instrumented run. Call `perk.startTracking()` to reset the
measurement window. Tests run serially.

For a handler, `assertionObserved` indicates a successful Playwright
expectation between a hit and the next handler hit in the same test.
A two-click sequence might reasonably have a single assertion at the end.
The interactive HTML report links each point to the tests that hit it.
`lcov.info` covers line-addressable template probes. It does not measure
Rust line coverage. To compare runs, save a copy of `report.json` and use
`perk coverage --baseline previous.json`. To narrow the results to changed
lines since a commit, use `perk coverage --changed HEAD`.

Use `- accessibility: true` or `await perk.expectAccessible()` for an axe
audit. Use `- offline: true` to disconnect the current browser context and
`- offline: false` to reconnect. `perk test --mode server` runs the Rust
test targets for the selected package.
