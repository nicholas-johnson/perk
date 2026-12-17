# perk-cli

The `perk` command for [Perk](https://perk-rs.com), a small web framework that
renders pages in Rust and ships just enough JavaScript.

```bash
cargo install perk-cli
perk new my-app
cd my-app && perk dev
```

`perk new` writes a working app: a prerendered home page, a counter with
browser state, a page that loads data from a Rust resolver, a layout, a
component and tests. `--tailwind` turns on Tailwind.

| Command | What it does |
|---|---|
| `perk new <path>` | Creates an app |
| `perk add page blog/[slug]` | Adds a page; also `add layout <dir>` and `add component <Name>` |
| `perk dev` | Runs the app; rebuilds, restarts and updates open pages on save |
| `perk test --coverage` | Runs browser scenarios and reports coverage |
| `perk lsp --stdio` | Starts the language server |
| `perk check` | Checks templates without compiling Rust. Use `--json` for structured diagnostics |
| `perk routes` | Lists routes, static or per-request, with JS and CSS bytes |
| `perk build [dir]` | Release build, then prerenders into `dist/` |
| `perk serve [addr]` | Runs a release build |
| `perk native doctor` | Checks that this machine can build the phone app |
| `perk native run ios` | Builds the app's `.native.perk` screens into a debug app and opens it in a simulator; also `run android` |
| `perk native build ios` | Builds the signed `.ipa` for the App Store; `build android` builds the `.aab` for Google Play |

- CLI reference: <https://perk-rs.com/docs/cli/>
- Getting started: <https://perk-rs.com/docs/getting-started/>
- Ship a phone app: <https://perk-rs.com/tutorials/phone-app/>
- Source: <https://github.com/nicholas-johnson/perk>

Licensed under either of MIT or Apache-2.0, at your option.
