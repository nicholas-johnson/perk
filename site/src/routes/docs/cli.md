---
title: CLI
description: The perk command — new, add, dev, check, routes, build, serve and native — and the serve and build commands every app has.
section: Reference
order: 606
---

The `perk` command creates apps, adds pages to them, and runs them while you work. It wraps Cargo rather than replacing it: pages still compile in an ordinary `cargo build` through your crate's [`build.rs`](/docs/compiler-api/), and your app is still a normal Rust binary whose `main` you own.

## Installing

Install the command from crates.io:

```bash
cargo install perk-cli
```

To try unreleased changes, install it from the repository instead with `cargo install --git https://github.com/nicholas-johnson/perk perk-cli`.

Inside a checkout of the repository you can also run it without installing, as `cargo run -p perk-cli -- <command>`.

## Commands

| Command | What it does |
|---|---|
| `perk new [path]` | Creates an app, a static site, a blog or a dashboard. |
| `perk add <kind> <name>` | Adds a page, layout or component to an app. |
| `perk dev` | Runs the app, and on every save rebuilds it, restarts it and updates open pages. |
| `perk check` | Compiles every page, layout and component and reports errors, without running Cargo. |
| `perk test` | Runs [browser tests](/docs/testing/) written in YAML or TypeScript. Add `--ui` for the harness, `--coverage` to measure exercised code or use `perk test mcp` for a stdio server. |
| `perk browser` | Opens a persistent page for shell commands. Start with `perk browser open /` and finish with `perk browser close`. |
| `perk coverage` | Reads the latest test report. Use `--json`, `--uncovered` or `--open`. |
| `perk types` | Prints TypeScript declarations for web routes, data and action replies. |
| `perk routes` | Lists every route, which clients it has, how it is served, and the JavaScript and CSS it ships. |
| `perk build [dir]` | Runs the app's own `build` command from a release build. |
| `perk serve [addr]` | Runs the app's own `serve` command from a release build. |
| `perk native inspect` | Shows the widget catalogue or [a route’s data and state bindings](#inspect-and-replay-native-screens). |
| `perk native replay` | Runs a [local interaction fixture](#inspect-and-replay-native-screens) with synthetic responses and a controllable clock. |
| `perk native <command>` | Use `doctor`, `run` and `build` for [native screens](/docs/native-screens/) on [macOS](/docs/macos/), iOS and Android. |

`perk --help` lists them, and `perk <command> --help` shows a command's options. Every command that acts on an app takes `-p <package>`. Without it, the command uses the only binary package in the workspace that depends on `perk`, or the one whose directory you are in.

### perk new

Run `perk new` in a terminal to choose a project directory, starter, hosting mode and Tailwind CSS. Press Enter to accept a default. If you supply the path or a flag, Perk skips the corresponding question.

```text
$ perk new
Project directory [my-app] journal
  1. App         A starter project with example pages
  2. Blog        A static site with a sample post
  3. Dashboard   A Rust server with a demo sign-in
Which starter? [1] 2
Enable Tailwind CSS (requires the Tailwind CLI)? [y/N] y
```

The blog is always static. The dashboard needs a Rust server, so only the app starter asks about static hosting. If you enable Tailwind, run `npm install` in the project directory before `perk dev`.

To skip the questions, pass `--yes` (`-y`). Perk also skips them when `CI` is set or when standard input or standard error is redirected. Supply a path in these cases, or use `--interactive` to ask the questions anyway.

```bash
perk new my-app --yes
perk new journal --template blog --tailwind --yes
perk new team --template dashboard --yes
```

Anyone can enter the dashboard's demo account. Replace the demo sign-in action before serving private data.

The default app has these files.

```text
my-app/
├── Cargo.toml
├── perk.toml          settings: CSS scoping, Tailwind, address, sessions
├── build.rs              compiles src/routes into Rust and JavaScript
├── README.md
├── src/
│   ├── lib.rs            AppState and app()
│   ├── main.rs           `serve [addr]` and `build [dir]`
│   ├── sources.rs        the `greeting` resolver
│   ├── lib/Card.perk       a component
│   └── routes/
│       ├── layout.perk     navigation and site-wide styles (`<style global>`)
│       ├── index.perk      prerendered, ships no JavaScript
│       ├── counter.perk    `$state` and click handlers
│       └── hello.perk      loads `greeting` on the server
└── tests/pages.rs        requests against the real router
```

| Option | Meaning |
|---|---|
| `-y`, `--yes` | Skip questions and accept defaults for unspecified options. |
| `--interactive` | Ask questions even in CI or with redirected input. |
| `--template <name>` | Choose `app` (default), `blog` or `dashboard`. |
| `--name <name>` | The package name. Defaults to the last part of the path. |
| `--static` | Writes `[build] output = "static"`, a `public/` directory with a favicon, and `.github/workflows/pages.yml`. The home page and an about page replace the counter and the per-request page. Set `[build] base` before deploying to a subdirectory. See [A static site](/docs/prerendering/#a-static-site). |
| `--tailwind` | Turns on [Tailwind](/docs/styling/) with `[build] tailwind = true` in `perk.toml`, uses utility classes in the layout, and adds a `package.json` for the Tailwind CLI. Run `npm install` before the first build. |
| `--perk-path <dir>` | Depends on a local checkout of the repository instead of crates.io. |
| `--git <url>` | Depends on Perk from this Git URL. |

By default the app depends on the crates.io release that matches the command's version: `perk` 0.21.x writes `perk = "0.21"` and `perk-compiler = "0.21"`.

The path must not exist or must be empty. When it is inside a Cargo workspace, the app is added to the workspace's `members`. When that workspace is the Perk repository itself, the app depends on the crates by path, so it builds against your local changes.

### perk add

```bash
perk add page about           # src/routes/about.perk          → /about
perk add page blog/[slug]     # src/routes/blog/[slug].perk    → /blog/{slug}
perk add layout blog          # src/routes/blog/layout.perk
perk add component UserCard   # src/lib/UserCard.perk
```

`add page /` creates the home page, and `add layout /` the app-wide layout. Routes follow the same rules as the compiler (see [Pages and routes](/docs/pages-and-routes/)): several `[param]` segments, a rest segment (`[...slug]`) in last place, and optional segments (`[[slug]]`). `layout` is not a page name. `add` refuses to overwrite a file, and refuses a page whose route an `index.perk` already serves. The CLI shares the compiler's route parser. Quote paths containing brackets or parentheses in the shell.

```sh
perk add layout '(library)'
perk add page '(library)/book/[id=int]'
perk add page '(library)/book/new@(library)'
```

Component names are PascalCase.

### perk dev

```bash
perk dev
```

| Option | Default | Meaning |
|---|---|---|
| `--addr <host:port>` | `[server] addr` from [`perk.toml`](/docs/configuration/), or `127.0.0.1:3000` | Where to listen. |
| `--release` | off | Build with the release profile. |
| `--offline` | off | Pass `--offline` to Cargo. |
| `-- <args>` | `serve` | Arguments for the app. |

`perk dev` builds the app and runs it. Then it watches the workspace, and when a file changes it rebuilds, restarts and updates the pages you have open. A stylesheet-only change swaps the `<link>` and leaves everything else alone. Other changes update the page node by node and carry `$state` over. The dev process owns the listening socket, so requests made during a restart wait instead of failing, and sessions are saved under `target/perk-dev/`, so you stay signed in. A failed build keeps the last good one running and shows the compiler's error over the page.

The app must bind with `perk::dev::listener(addr)`. Apps made by `perk new` do; elsewhere it replaces `tokio::net::TcpListener::bind`.

### perk check

```bash
perk check
```

Runs the page compiler directly on `src/routes` and `src/lib`, with the app's `perk.toml`, and reports compiler and template diagnostics. It does not compile Rust. Use `cargo check` for that. Without `-p` it checks every app in the workspace. It exits with status 1 if any page fails.

In Perk 0.10, Rust checks nullable field access and common scalar component props by default. For a nullable string, use `{profile.nickname?.length ?? 0}` or guard the access with `{#if profile.nickname}`. Passing a number to a string prop also fails the check.

For stricter checks of web scripts marked `lang="ts"`, template expressions and component calls, run these commands in the app directory.

```bash
npm install --save-dev typescript@5.9.3
perk check --typescript --json
```

This opt-in check uses Node on the developer machine or in CI. It uses strict compiler settings and the fields projected for each view. It does not load project TypeScript plugins or custom compiler options. The default check and deployed server need no Node runtime.

### perk lsp

Configure your language client to run `perk lsp --stdio` for `.perk` files. The [VS Code and Cursor extension](https://github.com/nicholas-johnson/perk/tree/main/editors/vscode) starts the server automatically in a trusted workspace.

Try completion inside an imported component tag or on a projected field. Use go-to-definition on an imported resolver to jump to its Rust function. The editor uses unsaved documents. In Perk 0.10, use Find References and Rename Symbol on a component prop to update its callers. Renaming `title` to `heading` changes `<Card {title} />` to `<Card heading={title} />`. You can also expand attribute shorthand from the code actions menu.

For the optional TypeScript checks, launch `perk lsp --stdio --typescript` or enable `perk.languageServer.typescript` in VS Code user settings and reload the window.

For workspace-wide checks, run `perk check --json`. It prints a JSON array with file paths, zero-based UTF-8 byte offsets (`start` inclusive and `end` exclusive), one-based lines and columns, severity, message and optional help. Errors fail the check. Accessibility warnings about labels, image alternatives and keyboard controls are advisory.

### perk types

```bash
perk types > src/perk.d.ts
# For apps with src/operations.toml
perk types --operations > src/operations.d.ts
```

Run this in the app directory after changing routes or templates. Use `-p <package>` to select a workspace app. Perk also generates the declarations in Cargo's `OUT_DIR` on each build.

When a contract exists, the default output includes an `Operations` interface. The `--operations` option emits a declaration for the [typed remote operations](/docs/data-sources/#typed-remote-operations) module.

For a route pattern `R` from `perk routes`, use `Params<R>` for URL parameters, `Handoff<R>` for the inline JSON or `null`, and `ClientSources<R>` for client-loaded sources. Field paths follow the compiler's projections. Perk 0.10 infers common primitives, nullable fields and lists from saved resolver signatures and structs in `src/sources.rs` or `src/sources/mod.rs`. It also follows local modules, imports, re-exports and aliases. Narrow unknown values before use, particularly for custom serializers.

The account demo can use these declarations in a TypeScript module beside `perk.d.ts`.

```ts
import type { Handoff } from "./perk";

function greeting(payload: Handoff<"/account">): string {
  const name = payload.s.account?.displayName;
  return typeof name === "string" ? name : "Guest";
}
```

`Validation` describes the web form's `feedback` and `values`. Ordinary web forms return HTML or redirect. `EnhancedResult` describes the browser event from [enhanced forms](/docs/form-actions/#progressive-enhancement). `ActionResult` describes the native client's JSON response with either `redirect` and `token` or `errors` and `values`.

### perk routes

```text
$ perk routes
route             clients      mode      JS bytes CSS bytes  JS breakdown (page/core/load/nav/life/forms)  gzip
/account/profile  web          request      14178       564  2660/5769/2119/0/0/3630                      6382
/account          web, native  request      12773       976  4885/5769/2119/0/0/0                         5265
/article          web          static           0       678  0/0/0/0/0/0                                  0
/                 web, native  static           0       622  0/0/0/0/0/0                                  0
/login            web, native  request          0       622  0/0/0/0/0/0                                  0
/notifications    web          request       9499       256  3730/5769/0/0/0/0                            4022
```

`web`, `native`, or `web, native` says which view files exist. `static` routes are prerendered once; `request` routes render per request. A phone-only screen is `screen`: it is not an HTML route. JS bytes include the page, core runtime, loader, navigation, lifecycle and form modules used on a cold visit. The last column estimates their combined size in bytes after gzip compression. CSS bytes leave out the Tailwind stylesheet. See [Performance](/docs/performance/#javascript-per-route) and [Native screens](/docs/native-screens/).

### perk build and perk serve

```bash
perk build dist
```

```bash
perk serve 0.0.0.0:8080
```

These build the app with `--release` and run its own `build [dir]` and `serve [addr]` commands. Without an argument, the directory is `[build] dist` and the address is `[server] addr` from [`perk.toml`](/docs/configuration/) (after `PERK_SERVER_ADDR`), defaulting to `dist` and `127.0.0.1:3000`. Pass `--debug` to skip the release profile. They work with any app whose `main` has those two commands, which includes apps made by `perk new` and the account demo.

### Inspect and replay native screens

```sh
perk native inspect --widgets --json
perk native inspect /editors --json > before.json
perk native inspect /editors --compare before.json --json
perk native replay /editors tests/editors.json --json
```

Run in the app directory or add `-p package`. The widget catalogue lists built-in attributes and events. Route inspection reports file locations, component paths, writable targets, dependencies, argument expressions, timers and the reason for each projected field. It warns about per-row requests and whole records with conflicting nested spellings. The report contains template literals. Keep examples synthetic.

Use `--compare 0.16` to isolate the effect of the new projection rules on the current source. To include template changes, save `--baseline-0.16 --json` on the released source and compare that report on the new checkout. The diff lists added and removed fields and argument contracts, newly selected whole values and possible key changes. Review the diff before updating a server used by installed clients.

Replay reads a JSON object with optional `width` and a `steps` array. It never sends HTTP requests or submits commands. Start with an empty array to see widget IDs, labels and initial request tickets. The trace starts at time zero and shows changed and removed state, active instances, pending tickets, new reads, ignored replies and resolved controls after each step.

```json
{
  "steps": [
    {"reply": 2, "after": 3, "value": {"paragraph": {"original_text": "Hello"}}},
    {"event": "input", "label": "Draft A", "index": 0, "value": "My edit"},
    {"advance": 3},
    {"expect": {"requests": 2, "pending": 1, "values": ["My edit", "", "", ""]}}
  ]
}
```

| Step | Behaviour |
| --- | --- |
| `reply` | Give a ticket a JSON `value` or an `error` string. Optional `after` schedules delivery in seconds. Each initial server source has its own fixture ticket even when the real client batches them. |
| `event` | Use `id` or `label` with a zero-based `index` for repeated labels. Send a string `value` for text input or a staged file handle. A command click, or a handler that awaits `$command` or `$upload`, takes a synthetic `result` object. |
| `advance` | Move the clock forward by whole seconds, delivering scheduled replies and running due polls. |
| `refresh` | Request the source instance named by the trace. |
| `foreground` | Suspend polling with `false` and resume with `true`. |
| `expect` | Check cumulative `requests`, distinct `pending` tickets, ordered text field `values`, all widget `labels` or the complete `state`. A mismatch exits unsuccessfully and names the step. |

Replay exercises local assignments, reads and timers. Use the platform tests for native actions, scrolling, keyboard focus and the operating system lifecycle.


### perk native

```bash
perk native doctor           # can this machine build the apps?
perk native run macos        # a debug app on this Mac
perk native run ios          # a debug app in the iPhone simulator
perk native run android      # a debug app in the Android emulator
perk native build macos      # an ad hoc signed .app for local use
perk native build ios        # a signed .ipa for App Store Connect
perk native build android    # a signed .aab for Google Play
```

`perk native` turns the app's `.native.perk` screens into a native app. There is no Xcode or Gradle project to keep: each run writes one under `target/perk-native/<package>/`, from templates built into the command, holding the screens and the settings from [`[native]` in `perk.toml`](/docs/configuration/#native). The [phone app tutorial](/tutorials/phone-app/) walks through all of it.

On macOS 14 or newer, install Xcode 15 or newer or the matching Command Line Tools. From the Perk repository, run `cargo run -p perk-cli -- native run macos -p hello`. Perk builds a SwiftUI app under `target/perk-native/hello/macos/hello.app`, signs it for local use and opens a window. See [macOS apps](/docs/macos/) for shortcuts, local release builds and platform limits.

Tab and Shift-Tab move between controls, including individual list actions. Press Space or Return to activate a focused button, checkbox or linked row. The Navigate menu offers Back (`⌘[`) and Reload (`⌘R`). Reload preserves local screen state. Mac debug builds keep the session token in memory so rebuilding the app avoids Keychain prompts. Quitting the app ends access to that session.

`doctor` checks the Mac tools and mobile requirements, including Xcode 15 or newer and an iPhone simulator on iOS 17 or newer, which need a Mac, and a JDK (17 or newer), the Android SDK and a device or emulator. Android Studio brings all of the Android side. It exits with status 1 when no platform can be built.

`run` opens a debug app on the Mac or installs and launches it on a mobile device, starting a simulator or emulator if needed. Then it runs `perk dev`, unless the server is already listening, and the app redraws when you save a screen. A debug app talks to `[server] addr` on this machine. On Android that also works on a phone plugged in over USB.

| Option | Meaning |
|---|---|
| `--device <name>` | Mobile only. The simulator, emulator or connected phone to use, such as `"iPhone 16"`. The default is one that is already open, or else the newest. |
| `--no-dev` | Do not start `perk dev` when the server is not running. |
| `--offline` | Pass `--offline` to Cargo. |

`perk native build macos` writes `target/perk-native/<package>/macos/release/<package>.app`. Set `id` and an HTTPS `server` under `[native]`. An optional `icon` points to a 1024 × 1024 PNG relative to the crate. Perk packages standard and Retina sizes, using the Perk logo when you omit the icon.

Open the app directly in Finder. It runs without the CLI or `perk dev`. Sources and actions still need your deployed Rust server. Perk signs and verifies the bundle locally with an ad hoc signature. Public distribution requires separate signing and notarisation.

To try the self-contained Hello screen from the repository, use a placeholder origin. Its greeting and counter use only local state.

```bash
PERK_NATIVE_SERVER=https://hello.example.invalid cargo run -p perk-cli -- native build macos -p hello
```

On mobile, `build` makes the release file a store takes and prints where it wrote it: `target/perk-native/<package>/<package>.ipa` or `.aab`. Uploading it is yours to do, with Transporter or Xcode for the App Store and in the Play Console for Google Play. `build` needs more of `[native]` than `run` does:

| | `build ios` | `build android` |
|---|---|---|
| `id` | required | required |
| `server` | required, `https://` | required, `https://` |
| Signing | `apple_team`, and that team signed in under Xcode > Settings > Accounts | `android_keystore`, and its password in `PERK_ANDROID_KEYSTORE_PASSWORD` |
| `icon` | required, with no transparency | optional |

The keystore's passwords are read from the environment and are never written to a file. Set `PERK_ANDROID_KEY_PASSWORD` too when the key has a password of its own.

## The app's own serve and build

Your app's `main.rs` decides what commands it has. This is the one `perk new` writes:

```rust title=src/main.rs
use std::path::PathBuf;

#[tokio::main]
async fn main() {
    // perk.toml as it was at build time, with PERK_* overrides.
    let config = perk::config!().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    });
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        // `perk build [dir]`: write the prerendered pages and assets.
        Some("build") => {
            let out = args.get(1).map_or_else(|| config.build.dist.clone(), PathBuf::from);
            let app = my_app::app(true).configure(&config);
            let report = app.build(&out).await.expect("build failed");
            println!("{:<12} {:<8} {:>10} {:>10}", "route", "mode", "JS bytes", "CSS bytes");
            for r in app.routes() {
                let mode = if r.prerender { "static" } else { "request" };
                println!("{:<12} {:<8} {:>10} {:>10}", r.path, mode, r.js_bytes, r.css_bytes);
            }
            println!("\nwrote {} files to {}", report.files.len(), out.display());
        }
        // `perk serve [addr]`, and what `perk dev` runs.
        Some("serve") | None => {
            let addr = args.get(1).unwrap_or(&config.server.addr);
            // Under `perk dev` this adopts the dev server's socket instead.
            let listener = perk::dev::listener(addr).await.expect("bind");
            let local = listener.local_addr().expect("local address");
            // Browsers on plain http://localhost drop `Secure` cookies.
            let secure = config.server.secure_cookies.unwrap_or(!local.ip().is_loopback());
            // `[server]` and `[sessions]` from perk.toml.
            let app = my_app::app(secure).configure(&config);
            let router = app.into_router().await.expect("prerender failed");
            println!("listening on http://{local}");
            axum::serve(listener, router).await.unwrap();
        }
        Some(other) => {
            eprintln!("unknown command `{other}`; use `serve [addr]` or `build [dir]`");
            std::process::exit(2);
        }
    }
}
```

`perk::config!()` is the app's [`perk.toml`](/docs/configuration/) as it was at build time, with environment overrides, and `configure` applies its `[server]` and `[sessions]` keys. The template's file sets `[sessions] store = "file"`, so `serve` keeps sessions in `sessions.json` in the working directory and a restart keeps everyone signed in (see [Sessions](/docs/sessions/)). Under `perk dev` that file is ignored and sessions live under `target/perk-dev/` instead. Unless `[server] secure_cookies` says otherwise, `serve` marks the session cookie `Secure` unless it listens on a loopback address. Browsers refuse `Secure` cookies over plain HTTP, so on a LAN address signing in appears not to work; see [Troubleshooting](/docs/troubleshooting/#signing-in-does-nothing-on-plain-http).

### What the two commands rely on

| Call | Behaviour to know |
|---|---|
| `App::into_router()` | Prerenders every `prerender` route first and returns `Err` if any of them fails, for example because it read the session. |
| `App::build(dir)` | Writes prerendered routes as `<path>/index.html` (`/` becomes `index.html`), prerendered file routes, `404.html`, `public/`, and every asset under `_perk/assets/`; fails on [broken links](/docs/prerendering/#links-are-checked). Existing files are overwritten, not removed. Returns a [`BuildReport`](/docs/runtime-api/#compiled-output-types) listing the relative paths. |
| `App::routes()` | The compiled routes with `path`, `prerender`, `js_bytes` and `css_bytes`. |

The binary built by `cargo build --release` contains every page and asset, so `serve` needs nothing else at run time. The output of `build` is useful when a CDN or another web server should serve the static pages and assets directly; see [Deployment](/docs/deployment/).

## Commands in the repository

All of these run from the repository root.

| Command | What it does |
|---|---|
| `cargo test` | Runs the compiler, runtime and CLI unit tests, and the examples' acceptance and parity tests. |
| `cargo run -p account-demo -- serve [addr]` | Serves the demo app. It imitates a 25 ms round trip to its accounts service and keeps sessions in `sessions.json`. Sign in at `/login` as Alice or Bob. |
| `cargo run -p perk-cli -- dev -p account-demo` | The demo under `perk dev`. |
| `cargo run -p site -- build [dir]` | Builds this documentation site, compiling every `perk` sample and checking every link. |

## Things that do not exist yet

- Flags for minification, source maps, a base path or environment-specific config.
- Windows support. The `perk` command builds only on Unix (macOS and Linux), because `perk dev` hands its socket to the app in a way that needs Unix.
