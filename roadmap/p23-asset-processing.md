# P23 · Optional asset processing

[Roadmap](README.md) · Released in 0.15.0 · [Browser module lifecycle](p22-browser-module-lifecycle.md)

[Browser module assets](../site/src/routes/docs/styling.md#browser-module-assets) describes the two independent options. Tailwind scans local module dependencies. A configured command bundles the literal entries that need rebuilding. The page and stylesheet references use content fingerprints. The server and static export expose the same manifest at `_perk/asset-manifest.json`.

## Acceptance checks

Run the [integration test](../.github/scripts/module-assets.py) from the repository root. It installs no project dependencies. Pass a directory containing the two tools.

```sh
tools=$(mktemp -d)
npm install --prefix "$tools" esbuild@0.28.2 tailwindcss@4.3.5 @tailwindcss/cli@4.3.5
python3 .github/scripts/module-assets.py "$tools/node_modules"
```

The test builds Hello with no hooks first. It then enables both tools, adds a re-export and edits the imported class outside the default scan directories. It checks both fingerprints on each development rebuild, then exports under `/preview` with a custom Tailwind input and checks the generated references.

For the Node-free check, run `cargo run --locked -p navigation-demo -- build dist` with Rust and the platform linker on PATH and Node absent. The discussion layout continues to load its original public module. The [configuration guide](../site/src/routes/docs/configuration.md) lists the optional keys.

## P23.1 · Incremental asset builds

Released in 0.15.0. [Incremental builds](../site/src/routes/docs/styling.md#incremental-builds) describes cache invalidation and when Perk falls back to rebuilding.

The integration test records the actual esbuild and Tailwind invocations. It checks one esbuild batch on the first build, no calls after an unrelated public file changes, one entry after a local edit and both entries after a shared dependency changes. It also checks template-only changes, declared plugin inputs and switching from development to production.
