# Five Perk apps on web, iOS and Android

Follow the links in order. Each app has a small Rust server and separate web and native views. All examples use local demo data.

| App | Try it | What can go wrong |
| --- | --- | --- |
| [1. Hello](../hello) | Type a name and count back to zero. | A button stays enabled or a label goes stale. |
| [2. Todos](../todos) | Add, complete, filter and clear a task. | A form depends on JavaScript or tasks leak between sessions. |
| [3. Account](../account-demo) | Edit Alice’s profile, then switch to Bob. | A failed save changes the name or the previous user’s activity stays visible. |
| [4. Lending Library](../lending-library) | Borrow the last copy while another reader has the page open. | A retry issues a duplicate loan. |
| [5. Offline Checklist](../checklist) | Rename the same task offline and online. | An edit disappears after a restart or a conflict silently overwrites a title. |

## Set up the tests

From the repository root, use Rust with edition 2024 support, Node.js 22 or newer and npm. The paired tests reuse the dependencies pinned in the Perk Test runner.

```sh
npm ci --prefix crates/perk-test/runner
cargo run --locked -p perk-cli -- test -p hello install
node examples/tests/run.cjs --platform web
```

The web run builds the workspace CLI and the five servers, checks Rust behaviour, validates the gallery links and runs Playwright in Chromium. To run just the [Perk Test checks](../../crates/perk-test/runner/steps.test.cjs) and the [coordinator tests](paired.test.cjs), use `node --test crates/perk-test/runner/steps.test.cjs examples/tests/paired.test.cjs`.

For mobile, install Maestro and the relevant platform tools. Use `maestro` on PATH or set `MAESTRO_BIN` to the executable. Check the toolchains with `cargo run -p perk-cli -- native doctor`. iOS needs Xcode on macOS. Android needs a JDK, Android SDK and adb on PATH. Use dedicated test devices with English labels. Leave the example ports free and stop other runs on the same device.

```sh
xcrun simctl list devices available
adb devices
export IOS_DEVICE="your-simulator-UDID"
export ANDROID_SERIAL="your-running-emulator-serial"
node examples/tests/run.cjs
```

The full command builds and installs debug apps. It drives the selected devices, signs in as demo users and edits sample records. It runs each advanced pairing twice against fresh server data. On smaller machines run the platforms separately, shutting down the unused simulator or emulator.

## Continuous integration

The [CI workflow](../../.github/workflows/pages.yml) runs this suite on pull requests and on `main`. Each platform runs independently, so a web failure still leaves mobile results to inspect. To test a branch on hosted devices, use `gh workflow run pages.yml --ref BRANCH` with your pushed branch name.

| Job | Coverage |
| --- | --- |
| Web | Rust tests, test helpers, gallery and all five apps in Chromium |
| Android | Rust tests, helpers, five emulator flows and four Chromium pairings |
| iOS | Rust tests, helpers, five simulator flows and four Chromium pairings |

Each mobile job builds and installs all five apps. Both Library and Checklist must pass twice on each phone with fresh server data. The repeats are separate checks. A successful second run cannot replace a failed first run.

Open the workflow run to download the `examples-<platform>` reports or a failed job’s `diagnostics-<platform>` archive. The [report check](../../.github/scripts/check_examples.py) rejects missing, duplicate, blocked or unsuccessful results. A cancelled or skipped job cannot authorize a release. After fixing a failure, rerun the checks on the corrected commit.

Run `python3 -B .github/scripts/test_release.py` at the repository root to exercise the release checks locally. These tests use temporary reports and Git repositories and never tag the project or publish packages.

## Repeat a check

```sh
node examples/tests/run.cjs --only rust
node examples/tests/run.cjs --app todos --platform web
node examples/tests/run.cjs --platform ios --only ui
node examples/tests/run.cjs --platform android --app checklist --only paired
```

Use `--installed` only to reuse a current build on the same device. The report under `target/showcase/<run>/report.json` lists passes, failures and blocked checks. Each log path is relative to that report. The paired runs also keep their generated Maestro flows and device artifacts in this directory. A failed or blocked run exits unsuccessfully. Perk Test keeps individual app reports in `target/perk-test/results`. To rerun a specific browser test, use `target/debug/perk test -p hello --filter "Local greeting"`.

## What the paired tests do

[The coordinator](paired.cjs) keeps a real Chromium page open while Maestro drives the phone. A local control server runs each browser step in order. The phone’s app connects to a temporary forwarding port and Chromium connects to the Rust server directly. Both use the same isolated data directory.

- **Library.** Start with the same available copy. Let one reader borrow it, then submit the stale form from the other screen. Return the book and reverse the roles.
- **Checklist.** Cut active phone connections and block new ones, leaving the browser online. Edit on the phone, relaunch without clearing data and check the pending change. Edit in Chromium, reconnect and exercise both conflict choices. Also merge independent Done and Star changes.

The [request helpers](support.rs) let the [library](../lending-library/tests/loans.rs) and [checklist](../checklist/tests/edits.rs) tests make concurrent requests with browser cookies and native tokens, without starting either device.

The outage simulates loss of contact with the server. Device radios and system network settings stay unchanged. See the [implementation log](../FRICTION.md) for fixes and remaining limits.

## Troubleshooting iOS startup

If Xcode opens the app but leaves the Maestro XCUITest runner suspended, try `node examples/tests/run.cjs --platform ios --resume-ios-driver` on a dedicated simulator. Use the exact UDID. This opt-in [helper](ios-driver.cjs) sends a single `SIGCONT` to a new Maestro driver that is still stopped after 12 seconds. It ignores existing processes, other devices and drivers seen running. Leave this off during debugging. The normal command never sends this signal.

Recovery is best effort. If the driver starts running and then stops, the helper leaves it alone. Check Xcode and the selected simulator if startup still times out. An XCTest error while reading the screen during a test is a separate failure. See the [Checklist repeat notes](../FRICTION.md#xctest-stalled-after-the-second-offline-restart).
