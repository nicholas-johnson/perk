---
title: What’s new in Perk 0.15
description: Upgrade from 0.14, bundle browser modules with esbuild and let Tailwind discover classes in imported files.
section: Start here
order: 104
---

## Upgrade from 0.14

```sh
cargo install perk-cli --version 0.15.0 --locked
```

Set `perk` and `perk-compiler` to `"0.15"` in Cargo.toml. Keep your features and use the same minor version for direct dependencies on `perk-config`, `perk-markdown` and `perk-test`. Run `cargo check`, review the lockfile changes, then run `perk check` and `cargo test --locked`. Rebuild your application and its assets together.

Existing `perk.toml` files work unchanged. If you construct `perk_config::BuildConfig` with a Rust struct literal, add `module_command: None` and `asset_inputs: vec![]` or use `..Default::default()`. See the [compatibility guide](/docs/compatibility/) for earlier releases.

## Follow a browser module

Suppose a page calls `useModule("./widget.js")` and `public/widget.js` imports a colour from `src/accent.js`. With Tailwind enabled, changing the class in `src/accent.js` now updates the stylesheet without editing a scan list. Perk follows local imports, re-exports and literal dynamic imports.

To try both Tailwind and esbuild, install the tools in your application directory.

```sh
npm install -D tailwindcss@4 @tailwindcss/cli@4 esbuild
```

Add the settings to your existing build section or create one.

```toml title=perk.toml
[build]
tailwind = true
module_command = ["./node_modules/.bin/esbuild", "{entry}", "--bundle", "--format=esm", "--minify"]
```

Either option works independently. Follow the [widget walkthrough](/docs/styling/#browser-module-assets) for the JavaScript files. Applications without hooks can still build without Node.

## Rebuild changed entries

Perk caches bundles by their inputs. With the command above, changing a shared file sends the affected entries to esbuild in one batch. Changing an unrelated public file skips both tools with the default Tailwind stylesheet. List extra files read by plugins under `asset_inputs`. See [incremental builds](/docs/styling/#incremental-builds) for cache limits and custom stylesheets.

## Inspect the export

Run `perk build` and open `dist/_perk/asset-manifest.json` in the default output directory. Look up `public/widget.js` and `tailwind` to find the JavaScript and CSS. Resolve each path relative to the manifest. A changed output gets a new URL. Original files under `public/` remain public.

The Rust server embeds the processed files. Neither the server nor a static host needs the build tools at runtime.
