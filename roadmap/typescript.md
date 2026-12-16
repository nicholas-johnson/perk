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

Resolver types are compiled later by Cargo. Perk knows field paths and iterated lists at template compilation time. Scalar values and whole-object reads therefore use `unknown`. Narrow values before using them. The handoff includes fields chosen for browser use, so fields referenced only by Rust rendering are absent.
