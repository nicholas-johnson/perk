# Perk for VS Code and Cursor

Syntax highlighting for [Perk](https://perk-rs.com) pages and components (`.perk` files).

- `<script>` blocks are highlighted as JavaScript and `<style>` blocks as CSS,
  with the editor's usual comment toggling and bracket matching inside them.
- `{expressions}` in text and attributes, including `onclick={() => …}`
  handlers and `args={{ … }}` objects, are highlighted as JavaScript.
- `{#if}`, `{:else}`, `{:else if …}`, `{/if}`, `{#each list as item, i}` and
  `{/each}` are highlighted as keywords.
- Components such as `<DataSource>` stand out from HTML elements, and
  `let:data` directives highlight the name they bind.

This extension only adds highlighting and editor basics. Errors still come
from `perk check` and `perk dev`.

## Install

- **VS Code:** search for "Perk" in the Extensions view, or
  `code --install-extension perk-rs.perk`.
- **Cursor:** search for "Perk" in the Extensions view (Cursor installs from
  Open VSX).
- **From a file:** `code --install-extension perk-0.1.0.vsix` (or `cursor …`).

## Emmet

To use Emmet abbreviations in `.perk` files, add this to your settings:

```json
"emmet.includeLanguages": { "perk": "html" }
```

## Developing

```bash
cd editors/vscode
npm install
npm run check      # tokenizes every .perk file in the repository
npm run package    # writes perk-<version>.vsix
```

`npm run check` uses the JavaScript and CSS grammars from your local VS Code
or Cursor install; set `VSCODE_EXTENSIONS` to its `extensions` folder if it
can't find them. `node scripts/check.mjs --dump FILE` prints each token's scopes.

To try changes, press F5 with this folder open, or package and install the
`.vsix`.

## Publishing

The `publisher` in `package.json` (`perk-rs`) must exist before the first publish.

- VS Code Marketplace: create the publisher at
  <https://marketplace.visualstudio.com/manage>, then `npx vsce publish`.
- Open VSX (used by Cursor, VSCodium and others): create a namespace with
  `npx ovsx create-namespace perk-rs`, then `npx ovsx publish perk-0.1.0.vsix`.
