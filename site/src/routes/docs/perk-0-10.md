---
title: What’s new in Perk 0.10
description: Upgrade from 0.9 and try template checks, direct page updates, parallel streaming and 37 new native controls.
section: Start here
order: 105
---

Try a component in the [playground](/playground/). Edit the counter, click the preview and switch to Rust or JavaScript to see the generated code. The compiler runs in your browser. Use a local app for Rust execution, data sources and multi-file projects.

## Upgrade from 0.9

Install the matching CLI and confirm which version is on your path.

```sh
cargo install perk-cli --version "0.10" --locked
perk --version
```

Update both entries in your app’s `Cargo.toml`, keeping any features you already use.

```toml
[dependencies]
perk = "0.10"

[build-dependencies]
perk-compiler = "0.10"
```

Run `cargo check`, `perk check` and `cargo test`, then commit the updated lockfile. Rebuild native apps to ship the updated runtime and screens. The separately versioned `perk-test` crate stays at 0.1.0. If you’re upgrading from 0.8, start with the [0.9 migration notes](/docs/perk-0-9/).

### Changes to check

- **Template diagnostics.** [Perk check](/docs/cli/#perk-check) now reports unsafe reads of nullable fields and mismatched scalar props. For an optional nickname, use `{profile.nickname?.length ?? 0}` or guard the read with `{#if profile.nickname}`. For stricter checks, install TypeScript in the app and run `perk check --typescript`.
- **Parallel streaming.** The compiler checks where a section can appear. Stream a whole list inside a `div` or `section` instead of individual list items. With scripts disabled, results appear below the shell in completion order. Choose [ordered streaming](/docs/server-loading/#ordered-html-streaming) when reading order matters.
- **Project creation.** [Perk new](/docs/cli/#perk-new) now asks about the starter, hosting and Tailwind in a terminal. Use `perk new my-app --yes` for the defaults. CI and redirected input skip prompts automatically.

## Try the new features

| Goal | What to try |
| --- | --- |
| Update text without replacing an element | The compiler generates [direct updates](/docs/blocks-and-updates/) for eligible text and attributes. An edited field inside the element keeps its focus and selection. |
| Show fast results first | Use [parallel streaming](/docs/server-loading/#parallel-streaming) for independent sections. Rust can send a summary while a slower list loads. |
| Refactor a component | Use [Rename Symbol](/docs/cli/#perk-lsp) on a prop to update its callers. A shorthand call such as `<Card {title} />` becomes `<Card heading={title} />` when the prop is renamed to `heading`. |
| Forward attributes | Declare `let { label: text, ...rest } = $props()` and pass the remaining known props to a child. See [components](/docs/pages-and-routes/) and [spread precedence](/docs/template-syntax/). |
| Build a phone form | Bind a quantity to a stepper, select a delivery method with a picker and review the order in a sheet. The [native catalogue](/docs/native-screens/#mobile-controls) adds 37 controls. Web components can now use names such as `Button` and `Screen`. |

Physical device checks for accessibility, media and lifecycle behaviour are still open. See the [roadmap](/docs/roadmap/) for current limits.
