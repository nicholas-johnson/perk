---
title: What’s new in Perk 0.14
description: Find unsupported Mac controls before packaging, test the account demo against an HTTP service and plan a server rollback.
section: Start here
order: 104
---

## Upgrade from 0.13

Install the matching CLI.

```sh
cargo install perk-cli --version 0.14.0 --locked
```

Set `perk` and `perk-compiler` to `"0.14"` in Cargo.toml. Keep your features and update any direct dependencies on `perk-config`, `perk-markdown` and `perk-test` to the same minor version. Run `cargo check`, review the lockfile, then run `perk check` and `cargo test --locked`. Rebuild generated assets and native apps together.

## Check a Mac build

A Mac build now stops when a screen uses a control the desktop runtime cannot display. The CLI lists the affected routes and controls, including those inside conditional branches and the fallback screen. For example, hiding an Audio player behind a condition still leaves it in the screen document. Remove that control from the Mac project or provide a supported alternative before rebuilding. Mobile playback is unchanged.

Follow the [Mac walkthrough](/docs/macos/) to try keyboard navigation, inspect the app bundle and check the full list of platform limits. The signature is for local use. Distribution still requires separate signing and notarisation.

## Test a service failure

The [account demo](https://github.com/nicholas-johnson/perk/tree/v0.14.0/examples/account-demo) can now call a loopback HTTP service. Leave `DEMO_ACCOUNTS_ADDR` unset to keep using the in-memory example. The [production checks](https://github.com/nicholas-johnson/perk/blob/v0.14.0/roadmap/p17-1-production-readiness.md) cover upstream failures, session handling, browser behaviour and streaming through Apache.

## Plan a rollback

The [compatibility guide](/docs/compatibility/) explains which components to update together and how to keep installed clients working during a server upgrade. Release checks install the packaged CLI, build applications from earlier releases and exercise a 0.12 Swift client against both servers. They verify that a session survives the upgrade and that logout still takes effect after rollback.
