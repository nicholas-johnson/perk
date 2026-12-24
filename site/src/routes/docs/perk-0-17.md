---
title: What’s new in Perk 0.17
description: Give each native editor its own state, load related records and test a screen without a device.
section: Start here
order: 104
---

## Upgrade from 0.16

```sh
cargo install perk-cli --version 0.17.0 --locked
```

Set `perk` and `perk-compiler` to `"0.17"` in `Cargo.toml`. Keep the features your app uses. Update direct dependencies on `perk-config`, `perk-markdown` and `perk-test` to the same version line. Run `cargo check`, review `Cargo.lock`, then run `perk check` and `cargo test --locked`. See the [upgrade checklist](/docs/compatibility/).

Rebuild the native apps. The compiler emits version 2 for documents that use component scopes, source instances or expression timers. Both clients still read version 1. The app version and the HTTP interface are independent of this file format.

**Review projections before deploying a server.** A read such as `item.paragraph.original_text` inside a click handler used to select the whole paragraph. The new compiler selects that field and preserves its spelling. A whole paragraph still has camelCase keys. Review old clients that expect `originalText` or a sibling field. Keep required fields in the deployed response or version the endpoint while those clients are installed.

With the new CLI, run the first command on the released 0.16 **source checkout**, then the second on the candidate. Use a concrete local path for a parameterised route.

```sh
perk native inspect /books/42 --baseline-0.16 --json > /tmp/released.json
perk native inspect /books/42 --compare /tmp/released.json --json
```

The baseline reconstructs the 0.16 projection rules. It cannot recover extra fields from an old executable or prove that an installed app works. Test that app against the new server and follow the [rollback policy](/docs/compatibility/#installed-clients-and-rollback). Archive regular `inspect --json` output alongside future releases.

## Reuse a native editor

The [two-editor example](https://github.com/nicholas-johnson/perk/tree/main/examples/native-controls) mounts two editors directly and two in a keyed list. Each editor owns its draft, loading status and command result. Give stateful rows a stable unique key. Reordering keeps drafts. Removing a row disposes its state. The same key inserted later starts clean. Keep a shared draft in the caller and pass an explicit binding if that is what the screen needs. Commands still submit one at a time per screen.

## Load related records

A client source can read an enclosing result in `args`. Use a conditional to guard an optional ID. Two client sources can use the same resolver with different arguments. Give them distinct `as` names if a refresh button outside their bodies needs to choose between them. A `poll` expression can read local state and loaded fields, return a whole interval in seconds or pause with `null`. See [native data sources](/docs/native-screens/#independent-and-dependent-reads).

## Reproduce an interaction

From the repository root, build the CLI with `cargo build -p perk-cli`. The [replay fixture](https://github.com/nicholas-johnson/perk/blob/main/examples/native-controls/tests/editors.json) delivers B first, edits and saves a row, reorders it, then delivers an obsolete reply after removal and reinsertion.

```sh
target/debug/perk native inspect /editors -p native-controls --json
target/debug/perk native replay /editors examples/native-controls/tests/editors.json -p native-controls --json
```

[Inspection and replay](/docs/cli/#inspect-and-replay-native-screens) use the local compiler and synthetic responses. Keep device tests for focus, scrolling, permissions and background transitions.
