# P12 · Developer experience

[Roadmap](README.md) · Released in Perk 0.10

## Check a view

Run `perk check --json` or start [the language server](developer-tools.md) with `perk lsp --stdio`. Both use the same Rust checker for nullable paths and common scalar prop types. For example, if a resolver returns `nickname: Option<String>`, use `{profile.nickname?.length ?? 0}` or guard the read with `{#if profile.nickname}`. Passing a number to a component that declares a string prop also produces a diagnostic at the call site.

For stricter checks install TypeScript locally and use `perk check --typescript` or `perk lsp --stdio --typescript`. See [TypeScript](typescript.md) for scope and setup. Only the developer machine or CI needs Node for this option.

## Follow a resolver

The [Rust index](../crates/perk-compiler/src/resolvers/index.rs) follows local modules, grouped imports, named re-exports and type aliases. It handles unambiguous glob imports conservatively. Macro-generated types, external crate internals and unsupported serialization stay unknown. Inference applies to the fields selected for each view. Resolving a struct never requests its other fields.

## Change a component API

Use Find References or Rename Symbol on a prop declaration or caller. Renaming a prop from `title` to `heading` turns `<Card {title} />` into `<Card heading={title} />`. The caller keeps its local variable. The editor also offers an action to expand attribute shorthand independently. Rename declines ambiguous edits such as spreads or names that would capture another binding. Rename types defined outside the component separately.

## Acceptance checks

- [x] [CLI and editor tests](../crates/perk-cli/tests/template_checks.rs) compare source locations across UTF-8 and UTF-16 and check unsaved corrections.
- [x] [Resolver tests](../crates/perk-compiler/src/resolvers/tests.rs) cover imported aliases and unknown serializers.
- [x] [Refactoring tests](../crates/perk-compiler/src/tooling/refactor.rs) and [protocol tests](../crates/perk-cli/tests/language_server.rs) exercise cross-file edits, unsaved callers, shadowed locals and unrelated props.
- [x] [Compiler tests](../crates/perk-compiler/src/tooling/tests.rs) compare generated Rust, browser output and native documents and check field projection boundaries.
