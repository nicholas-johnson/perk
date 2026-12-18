# TypeScript in Perk

[Roadmap](README.md) · [P1](p1-svelte-syntax.md)

Use `lang="ts"` on a page or component script. Perk parses TypeScript in Rust and erases supported types at build time. The browser receives JavaScript. No TypeScript compiler or Node process runs on the server.

```svelte
<script lang="ts">
  type Quantity = number;
  let count: Quantity = $state(0);

  function add(amount: Quantity): void {
    count += amount;
  }
</script>

<button onclick={() => add(1)}>{count}</button>
```

The supported subset includes variable, parameter and return annotations, type aliases, interfaces, generics, type assertions, `satisfies`, non-null assertions and separate `import type` declarations. Keep runtime TypeScript features such as enums in imported `.ts` files bundled with esbuild. Write JavaScript in event attributes. Templates and derived expressions still use Perk's expression grammar.

Type erasure preserves byte positions for diagnostics. It checks syntax only. Use a TypeScript checker for external modules. A script consisting entirely of type declarations adds no page JavaScript.

## Export the app's types

Perk writes `perk.d.ts` in the build output directory alongside `perk_generated.rs`. To make declarations available at a stable path, run the following from your app directory after editing routes or templates.

```sh
perk types > src/perk.d.ts
```

Use `perk types -p account-demo` from the workspace root to print the account demo declarations. Route keys follow the compiled patterns printed by `perk routes`, including `/blog/{slug}` for a dynamic page.

```ts
import type { Handoff, ClientSources } from "./perk";

type Account = Handoff<"/account">;
type Activity = ClientSources<"/account">["activity"];

function displayName(payload: Account): string {
  const value = payload.s.account?.displayName;
  return typeof value === "string" ? value : "Guest";
}
```

| Export | Meaning |
| --- | --- |
| `Route` | Union of the application's web route patterns |
| `Params<R>` | String parameters for route R |
| `Handoff<R>` | Inline browser JSON or `null` for a page without a payload |
| `ClientSources<R>` | Map of the sources loaded with `load="client"` to their projected fields |
| `Validation` | Web form feedback and submitted values |
| `ActionResult` | Native JSON action response, discriminated by `"redirect" in result` or `"errors" in result` |

Web form success still uses HTTP redirects. Invalid forms render HTML with feedback. The generated action types describe existing responses and do not add a browser protocol.

## Projected Rust types in P6

The 0.9 compiler reads top-level async resolver signatures and matching named structs in `src/sources.rs` or `src/sources/mod.rs`. It maps Rust strings, booleans and common numeric fields to TypeScript primitives. `Option<T>` adds `null`. Lists include only the item fields selected by that view. A template read of `displayName` can resolve to `display_name` in Rust.

The generated shapes still allow missing fields. Unknown types and whole-object reads stay `unknown`. Custom Serde attributes can prevent inference. Neither the resolver index nor the editor adds fields to the browser handoff. Use `cargo check` for Rust and a TypeScript checker for code that consumes the generated declarations.

## Template checking in Perk 0.10

[P12](p12-developer-experience.md) adds a Rust check for nullable reads and scalar props to `perk check` and `perk lsp`. Resolver inference follows local Rust modules, imports and aliases. Unsupported serializers remain `unknown`.

For stricter checking, run these commands in the app directory.

```sh
npm install --save-dev typescript@5.9.3
perk check --typescript --json
```

Use `perk lsp --stdio --typescript` for the same checks on unsaved documents. The CLI never installs dependencies. Only enable this option in trusted projects because Node loads the project's TypeScript package.

The checker builds in-memory documents for web scripts marked `lang="ts"`, template expressions, event handlers and component calls. It checks calls to typed components from JavaScript templates too. Resolver declarations describe the current view's projection. Errors map back to the authored script or expression. Generated expressions may highlight a whole expression.

The checker uses strict ES2022 settings, bundler resolution and the app's `$lib` alias. It does not read custom tsconfig options, run plugins or check native screens. Use the project's own TypeScript command for standalone modules. Neither checker changes generated JavaScript or server runtime dependencies.
