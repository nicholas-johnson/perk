# Perk for VS Code and Cursor

Language tools for [Perk](https://perk-rs.com) pages and components (`.perk` files).

- `<script>` blocks are highlighted as JavaScript and `<style>` blocks as CSS,
  with the editor's usual comment toggling and bracket matching inside them.
- `{expressions}` in text and attributes, including `onclick={() => …}`
  handlers and `args={{ … }}` objects, are highlighted as JavaScript.
- `{#if}`, `{:else}`, `{:else if …}`, `{/if}`, `{#each list as item, i}` and
  `{/each}` are highlighted as keywords.
- Components such as `<DataSource>` stand out from HTML elements, and
  `let:data` directives highlight the name they bind.

The development extension launches `perk lsp` in trusted workspaces. It reports compiler errors and accessibility warnings while you type. Request suggestions with Ctrl+Space and use F12 to open a component or a Rust resolver field. A saved `src/sources.rs` or `src/sources/mod.rs` supplies resolver metadata.

## Try the development build

Build the CLI with `cargo build --locked -p perk-cli` at the repository root. Set `perk.languageServer.path` in your user settings to the absolute path of `target/debug/perk`. Set `perk.languageServer.enabled` to false to use only the grammar. Reload the window after changing settings.

With perk-cli 0.10 or newer, use Shift+F12 to find references and F2 to rename a prop across components and callers. Code actions can expand attribute shorthand. The built-in Rust checker reports nullable reads and common prop type errors.

For stricter web template checks, install Node and run `npm install --save-dev typescript@5.9.3` in the app. Set `perk.languageServer.typescript` to `true` in user settings and reload. This machine setting defaults to off. The checker loads the local TypeScript package in trusted workspaces. Run `perk check --typescript` in CI for equivalent checks.

Run the packaging commands below and install the local VSIX. Use perk-cli 0.9 or newer for language server support. Other editors can launch `perk lsp --stdio` for the `perk` language and `*.perk` files. The protocol uses full text changes and UTF-16 positions.

## Install

- **VS Code:** search for "Perk" in the Extensions view, or
  `code --install-extension perk-rs.perk`.
- **Cursor:** search for "Perk" in the Extensions view (Cursor installs from
  Open VSX).
- **From a file:** `code --install-extension perk-<version>.vsix` (or `cursor …`).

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

Run `npm run vscode:prepublish` to bundle the client. To try changes, press F5 with this folder open, or package and install the
`.vsix`.

## Test the extension host

Build the CLI and extension first. From the repository root, make a disposable app using `target/debug/perk new`. Put the development CLI on PATH and launch the editor using an isolated profile. The test edits and reverts the generated hello page. Use an empty test workspace for each run.

```sh
testdir=$(mktemp -d)
export PATH="$PWD/target/debug:$PATH"
perk new "$testdir/example" --yes --perk-path "$PWD"
code --user-data-dir="$testdir/profile" --extensions-dir="$testdir/extensions" \
  --extensionDevelopmentPath="$PWD/editors/vscode" \
  --extensionTestsPath="$PWD/editors/vscode/test/language-server.cjs" "$testdir/example"
```

Use `cursor` for the equivalent Cursor check.

## Publishing

The `publisher` in `package.json` (`perk-rs`) must exist before the first publish.

- VS Code Marketplace: create the publisher at
  <https://marketplace.visualstudio.com/manage>, then `npx vsce publish`.
- Open VSX (used by Cursor, VSCodium and others): create a namespace with
  `npx ovsx create-namespace perk-rs`, then `npx ovsx publish perk-<version>.vsix`.
