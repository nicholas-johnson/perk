# P6 · Developer tools

[Roadmap](README.md) · [Previous milestone](p5-advanced-features.md) · [Next milestone](p7-syntax-and-reactivity.md)

**Implemented in Perk 0.9.**

Use the compiler as the source of truth for editor feedback. A developer should be able to follow a field from a template to its resolver and see the same diagnostic in the editor and in `perk check`.

## Delivery order

1. **Diagnostics.** Preserve file and span information through component expansion and generated code. Expose structured errors from the [compiler](../crates/perk-compiler/src/lib.rs). Test incomplete documents and unsaved buffers.
2. **Language server.** Publish diagnostics, completion and go-to-definition through the Language Server Protocol. Start with component imports, props, route parameters, local state and source names. Provide a thin VS Code extension and document how other editors start the server.
3. **Projected types.** With [P1](p1-svelte-syntax.md), generate types for the fields each browser view receives. Include nullable fields, list items, action outcomes and route parameters. Keep type checking separate from erasing TypeScript annotations.
4. **Accessibility.** Warn about missing control labels, missing image alternatives and interactive elements without keyboard support. Distinguish native widget labels from HTML attributes.
5. **Starter projects.** Offer a blog and dashboard alongside the current starter. Build and test each generated project.

## Acceptance checks

- [x] A misspelled prop points to the original component use in both the CLI and editor.
- [x] A shadowed name resolves to the nearest declaration.
- [x] A resolver field omitted from the browser projection is absent from browser completions.
- [x] A broken page does not prevent completion in another file.
- [x] Installing editor tooling changes neither the server binary requirements nor browser output.
- [x] A static blog and a session dashboard compile and ship their own tests.

## Try Perk 0.9

Install the CLI with `cargo install perk-cli --version "0.9" --locked`. Run these commands from the repository root.

```bash
perk check --json -p account-demo
perk types -p account-demo
perk lsp --stdio
```

The last command waits for an LSP client. Configure your editor to launch it for local `.perk` files. It uses full document synchronisation and UTF-16 positions. For VS Code and Cursor, see the [extension instructions](../editors/vscode/README.md). No editor service runs in a deployed app.

Use `perk new journal --template blog` for static posts and `perk new team --template dashboard` for a demo session and a protected resolver. Anyone can enter the demo. Replace its sign-in action before introducing private records.

## Perk 0.10

[P12](p12-developer-experience.md) adds template diagnostics, references, cross-file prop rename and an action to expand attribute shorthand. The default checker runs in Rust. Enable [strict TypeScript checks](typescript.md) with `perk check --typescript` and `perk lsp --stdio --typescript` in trusted projects.

## Scope and checks

- [Compiler tests](../crates/perk-compiler/src/tooling/tests.rs) cover name resolution, original spans, accessibility, private fields and byte-identical Rust and JavaScript during type inference.
- [Protocol test](../crates/perk-cli/tests/language_server.rs) drives `perk lsp` with an empty PATH and compares its errors to structured CLI output. The [extension test](../editors/vscode/test/language-server.cjs) exercises an actual editor.
- Editor diagnostics cover the current page, its ancestor layouts and imported components. Use `perk check` for routing conflicts, links and full-project checks, and `cargo check` for Rust errors.
- The compiler reads ordinary resolver signatures from saved Rust code. Type inference is conservative. Complex re-exports, macro-generated types, custom serialization and whole objects may require narrowing. See [TypeScript](typescript.md).
- Accessibility warnings cover common omissions. Manual keyboard, screen reader and native device testing remains necessary.
