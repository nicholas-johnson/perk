---
title: Compatibility and upgrades
description: How to upgrade to Perk 0.24, keep installed clients working and roll back a server.
section: Project
order: 705
---

**Upgrading from 0.23 to 0.24.** [Update the CLI and crates together](/docs/perk-0-24/#upgrade-from-0-23). Reactive routes are opt-in. Existing links keep their current behaviour until you declare paths with `page.routes`.

**Upgrading from 0.22 to 0.23.** [Update the CLI and crates together](/docs/perk-0-23/#upgrade-from-0-22). The Flux example uses the existing service API. Your screens need no changes.

**Upgrading from 0.21 to 0.22.** See [native services and effects](/docs/perk-0-22/). Rebuild native projects with the matching CLI. If you used custom `Canvas` or `RichText` components, check their names against the new built-in widgets.

**Upgrading from 0.20 to 0.21.** Follow the [Perk 0.21 release notes](/docs/perk-0-21/#upgrade-from-0-20). Rebuild browser assets and native apps with the matching toolchain.

**Upgrading from 0.19 to 0.20.** Follow the [keyed list release notes](/docs/perk-0-20/#upgrade-from-0-19). Rebuild browser assets and native apps with the matching toolchain.

**Upgrading from before 0.19.** Read the [mobile release notes](/docs/perk-0-19/). Drain old queues, back up the collection files and receipts, and deploy matching server and client builds. Capture revisions when opening editors. Resolve a conflict by operation ID. Check attachment policies, stable collection IDs and access lifetimes before rollout.

Perk is still on 0.x. The 1.0 freeze covers the application interfaces below. Until 1.0, patch releases preserve the documented interfaces of their minor line. A new 0.x minor can require migration. The current upgrade checks start from 0.11, 0.12, 0.13, 0.14, 0.15 and 0.16. These are migration paths, with no promise of ongoing fixes to those old branches.

## What stays compatible

| Interface | Commitment for 1.x |
| --- | --- |
| Templates | Documented web and native syntax, expression semantics, route matching, component props and events, bindings, server rendering and the supported widget attributes remain usable. Exact HTML whitespace and generated identifiers can change. |
| Rust | Documented public types, methods, traits, macros and feature flags remain source compatible. This includes `App`, `RequestContext`, actions, resolvers, sessions and the compiler build script entry points. Recompile when upgrading. |
| Generated output | Applications can keep calling documented entry points such as `generated::manifest()`. Regenerate Rust, JS, CSS, type declarations and native projects together. File layout, hashes, internal helpers, hidden exports and compiler intermediate formats may change. |
| CLI | Documented commands, flags, exit behaviour and machine-readable fields remain available. Accept additional JSON fields. Human-readable text and table formatting may change. |
| Configuration | Existing documented TOML keys, environment overrides, value meanings and defaults continue to work. New optional keys may appear. Check the oldest server before deploying new configuration to a mixed fleet. |
| Native protocol | Preserve the meaning and types of existing request headers, source data, action replies and error states. Readers must accept additional fields. Keep every field used by a supported installed screen. |

A patch fixes defects. A minor release can add compatible features. Removing a stable interface, changing its meaning or making previously optional input mandatory requires a major release after 1.0. Correcting behaviour that violates the documented contract can still affect applications that relied on a bug.

### Experimental features

The compiler playground integration, internal development event stream and generated host project internals are outside the 1.x application contract. Features explicitly labelled experimental or preview can change in a minor release with a migration note. Desktop distribution signing and store submission are outside the current CLI's local Mac build support. The supported web streaming modes are described in [server loading](/docs/server-loading/).

### Deprecation

Before removing a stable interface, publish its replacement, the first deprecated version and the earliest removal version in the upgrade guide. Add a diagnostic where practical, mark deprecated Rust items with `#[deprecated]` and keep a test for the old spelling. Allow at least one minor release with both paths before removal in a major release. For a security fix that requires immediate action, document the affected versions, mitigation, deployment order and rollback limits with the fix.

## Upgrade from 0.11, 0.12, 0.13, 0.14, 0.15 or 0.16

1. Commit your application, `Cargo.lock` and configuration. Record the deployed server and native app versions. Back up persistent sessions and application data. Run the existing tests first.
2. Install the matching CLI and update the direct dependencies together. Keep your feature flags. Treat `perk-test` as a separate dependency only if your project uses it directly.

```sh
cargo install perk-cli --version '=0.24.0' --locked
perk --version
```

```toml title=Cargo.toml
[dependencies]
perk = "0.24"

[build-dependencies]
perk-compiler = "0.24"
```

Use the same 0.24 line for direct dependencies on `perk-config`, `perk-markdown` and `perk-test`. Earlier projects can have a 0.1 test runner. Review the [0.12 changes](/docs/perk-0-12/) if starting on 0.11, the [0.13 changes](/docs/perk-0-13/) if starting before 0.13, the [0.14 changes](/docs/perk-0-14/) if starting before 0.14, the [0.15 changes](/docs/perk-0-15/) if starting before 0.15, the [0.16 changes](/docs/perk-0-16/) if starting before 0.16 and the [0.17 projection changes](/docs/perk-0-17/). The Todos and Account Demo migrations require no template or resolver edits.

3. Resolve the updated requirements once and review the lockfile diff. Commit the new lockfile. Reproduce the build in a clean checkout with the locked commands.

```sh
cargo check
perk check
cargo test --locked
cargo build --release --locked
```

4. Rebuild static output with `perk build` if used. Regenerate any checked-in declarations and rebuild native projects with the matching CLI. Follow [native configuration](/docs/configuration/#native) and the [Mac build instructions](/docs/macos/). Verify the original app's saved data, login, form submissions, links, static base path and native screens.
5. Deploy the server and its generated assets as a unit. Retain previous fingerprinted assets while older documents can reference them. Never reuse generated files from a different compiler build.

## Installed clients and rollback

The Perk package version, the app's `[native] version` and the bundled screen document version are independent. A native app carries its own screens and evaluator. The server sends projected data. Removing a field from the current template can remove it from that projection even while installed apps still read it.

For a 0.16 migration, [compare the native projections](/docs/perk-0-17/#upgrade-from-0-16) before deploying. Check for missing siblings and key changes where the old handler selected an entire record. Save the new `perk native inspect --json` report with each release so future comparisons include template changes.

1. Deploy an additive server change first. Test an old client against it. Keep old actions and projections working while releasing the new app. Use a separate versioned endpoint when a response cannot serve both clients.
2. Exercise the previous server against any data written by the new one. For an incompatible schema change, retain a compatible writer or plan a restore before deploying. Check that logout and revocation survive rollback. Restoring an old session snapshot can revive a revoked credential.
3. Raise `[native] min_version` only when users can install a compatible app. The check uses `Perk-App-Version`. Missing, malformed and older versions receive HTTP 426 with an update message when the gate is enabled. Browser requests are unaffected. See [turning old apps away](/docs/native-screens/#turning-old-apps-away).
4. If only the minimum was wrong, lower `PERK_NATIVE_MIN_VERSION` and restart a compatible server. For a binary rollback, restore the matching server, assets and configuration together. Keep the minimum high enough to reject incompatible clients. An older server cannot automatically undo writes or revoke an already distributed app.

The [release checks](https://github.com/nicholas-johnson/perk/blob/main/roadmap/p18-stability.md) describe the versions, fixtures and remaining device and storage risks.
