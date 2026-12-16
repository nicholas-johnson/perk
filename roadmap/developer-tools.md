# Developer tools

[Roadmap](README.md) · Start alongside [P0](p0-compiler-and-runtime.md)

Use the compiler as the source of truth for editor feedback. A developer should be able to follow a field from a template to its resolver and see the same diagnostic in the editor and in `perk check`.

## Delivery order

1. **Diagnostics.** Preserve file and span information through component expansion and generated code. Expose structured errors from the [compiler](../crates/perk-compiler/src/lib.rs). Test incomplete documents and unsaved buffers.
2. **Language server.** Publish diagnostics, completion and go-to-definition through the Language Server Protocol. Start with component imports, props, route parameters, local state and source names. Provide a thin VS Code extension and document how other editors start the server.
3. **Projected types.** With [P1](p1-svelte-syntax.md), generate types for the fields each browser view receives. Include nullable fields, list items, action outcomes and route parameters. Keep type checking separate from erasing TypeScript annotations.
4. **Accessibility.** Warn about missing control labels, missing image alternatives and interactive elements without keyboard support. Distinguish native widget labels from HTML attributes.

## Acceptance checks

- [ ] A misspelled prop points to the original component use in both the CLI and editor.
- [ ] A shadowed name resolves to the nearest declaration.
- [ ] A resolver field omitted from the browser projection is absent from browser completions.
- [ ] A broken page does not prevent completion in another file.
- [ ] Installing editor tooling changes neither the server binary requirements nor browser output.
