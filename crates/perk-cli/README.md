# perk-cli

The `perk` command for [Perk](https://perk-rs.com), a small web framework that
renders pages in Rust and ships just enough JavaScript.

```bash
cargo install perk-cli
perk new my-app
cd my-app
# If you enabled Tailwind, run npm install first.
perk dev
```

In a terminal, `perk new` asks for a project directory if you omit it. Pick an
app, blog or dashboard, choose static hosting where applicable, and decide
whether to enable Tailwind CSS. Press Enter for the defaults. The default app
includes a counter, a Rust resolver, a layout, a component and tests.

Flags such as `--template blog` and `--tailwind` answer individual questions.
Use `perk new my-app --yes` to skip all prompts. In CI or with redirected
input, Perk skips prompts automatically unless you pass `--interactive`.

| Command | What it does |
|---|---|
| `perk new [path]` | Creates an app |
| `perk add page blog/[slug]` | Adds a page; also `add layout <dir>` and `add component <Name>` |
| `perk dev` | Runs the app; rebuilds, restarts and updates open pages on save |
| `perk test --coverage` | Runs browser scenarios and reports coverage |
| `perk lsp --stdio` | Starts the language server |
| `perk check` | Checks templates without compiling Rust. Use `--json` for structured diagnostics |
| `perk routes` | Lists routes, static or per-request, with JS and CSS bytes |
| `perk build [dir]` | Release build, then prerenders into `dist/` |
| `perk serve [addr]` | Runs a release build |
| `perk native inspect /books/42 --json` | Lists state writes, source arguments, dependencies, timers and projected fields |
| `perk native inspect --widgets --json` | Lists built-in widgets, attributes, bindings and events |
| `perk native replay /editors tests/editors.json --json` | Exercises a screen with synthetic events, replies and a controllable clock |
| `perk native doctor` | Checks the native build tools for macOS, iOS and Android |
| `perk native run macos` | Opens a SwiftUI debug app on this Mac |
| `perk native build macos` | Builds and verifies an ad hoc signed release `.app` for local use |
| `perk native run ios` | Builds the app's `.native.perk` screens into a debug app and opens it in a simulator; also `run android` |
| `perk native build ios` | Builds the signed `.ipa` for the App Store; `build android` builds the `.aab` for Google Play |

Before updating a server for installed native clients, [compare the projections](https://perk-rs.com/docs/perk-0-17/) with the released version. The [two-editor example](https://github.com/nicholas-johnson/perk/tree/v0.24.0/examples/native-controls#independent-editors) includes a replay fixture.

- [Reactive routes on the web](https://perk-rs.com/docs/perk-0-24/)
- [The Flux pattern and native replay](https://perk-rs.com/docs/perk-0-23/)
- CLI reference: <https://perk-rs.com/docs/cli/>
- Getting started: <https://perk-rs.com/docs/getting-started/>
- Ship a phone app: <https://perk-rs.com/tutorials/phone-app/>
- Source: <https://github.com/nicholas-johnson/perk>

Licensed under either of MIT or Apache-2.0, at your option.
