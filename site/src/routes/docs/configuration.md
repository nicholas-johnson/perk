---
title: Configuration
description: perk.toml, the one settings file for the compiler, the running app and the perk command, with every key, its default, and its environment override.
section: Start here
order: 104
---

A Perk app keeps its settings in `perk.toml`, in the crate root next to `Cargo.toml`. Three readers share it:

- the **compiler**, from `build.rs`, reads `[build]`,
- the **app** reads `[server]` and `[sessions]` when it starts,
- the **`perk` command** reads the listen address and the output directory.

Every key is optional. A missing file, or a missing key, means the default.

## Every key

```toml title=perk.toml
[build]
css_scope = true                     # scope <style> blocks to their file
tailwind = false                     # one app-wide Tailwind stylesheet
tailwind_input = "src/tailwind.css"  # default: this file if it exists, else all of Tailwind
dist = "dist"                        # where `perk build` writes
output = "server"                    # or "static"
# base = "/docs"                    # prefix static URLs; "" makes them relative

[server]
addr = "127.0.0.1:3000"              # where `serve` and `perk dev` listen
secure_cookies = true                # default: unset, and the app decides
login_path = "/login"                # where pages that need a user redirect

[sessions]
store = "memory"                     # or "file"
path = "sessions.json"               # the file for store = "file"
# url = "redis://127.0.0.1/"         # the server for store = "redis"
# idle_minutes = 720                 # sign out after this long idle
```

### `[build]`

| Key | Default | Meaning |
| --- | --- | --- |
| `css_scope` | `true` | Scope each `<style>` block to the file that wrote it. See [Styling](/docs/styling/#turning-scoping-off). |
| `tailwind` | `false` | Generate one app-wide [Tailwind](/docs/styling/) stylesheet. `Build::new().tailwind()` in `build.rs` turns it on too. |
| `tailwind_input` | `src/tailwind.css` if it exists | Tailwind's input stylesheet, relative to the crate root. Without one, the build imports all of Tailwind and scans `src/routes` and `src/lib`. |
| `dist` | `dist` | Where `perk build` (and the app's own `build`) writes prerendered pages and assets. |
| `output` | `"server"` | `"static"` prerenders every page and makes anything that needs a server an error. See [A static site](/docs/prerendering/#a-static-site). |
| `base` | absent | How `App::build` writes root paths such as `/guide` and `/_perk/assets/…`. Absent leaves them, which is what `perk serve` uses. `"/docs"` prefixes them. `""` makes each URL relative to its page, so one `dist/` works at `/` and in a subdirectory. See [Deployment](/docs/deployment/#optional-export-static-files). |

`build.rs` reruns when the file changes. Options set in code with `perk_compiler::Build` win over the file.

### `[server]`

| Key | Default | Meaning |
| --- | --- | --- |
| `addr` | `127.0.0.1:3000` | Where the app's `serve`, `perk serve` and `perk dev` listen. A command-line address wins. |
| `secure_cookies` | unset | Whether the session cookie carries `Secure`. Unset, the app decides: `App` defaults to on, and the `serve` that `perk new` writes turns it off on a loopback address, where browsers use plain `http://`. |
| `login_path` | `/login` | Where a page or source that returns `Error::Unauthorized` redirects. |

### `[sessions]`

| Key | Default | Meaning |
| --- | --- | --- |
| `store` | `memory` | `memory` forgets every session when the process exits. `file` saves them to `path`, so a restart keeps everyone signed in. `redis` keeps them at `url`, so several processes share them; it needs the `perk` crate's `redis` feature. See [Sessions](/docs/sessions/). |
| `path` | `sessions.json` | The session file, relative to the working directory. |
| `url` | none | The Redis server for `store = "redis"`, such as `redis://127.0.0.1/`. Required with that store. |
| `idle_minutes` | 720 | Signs a visitor out after this many minutes without a request, on any store. |

`store = "redis"` without `url`, or in a build without the `redis` feature, stops the app at start-up with an error that says which.

Under `perk dev`, sessions always live in `target/perk-dev/<package>/sessions.json`, so a rebuild does not sign you out.

## Errors

An unknown section or key, or a value of the wrong type, fails the build with the file, line, column and key:

```text
error: perk.toml:3:1: unknown key `port` in [server], expected one of `addr`, `secure_cookies`, `login_path`
```

A section's key written at the top level gets an error saying which section it belongs in. A top-level `css_scope`, from before the file had sections, still works and means `[build] css_scope`.

## In the app

`perk::config!()` returns the app's `perk.toml` as it was when the app was built: the build script copies it into `OUT_DIR`, so a deployed binary needs no file beside it. `App::configure` applies `[server]` and `[sessions]`:

```rust title=src/main.rs
let config = perk::config!().unwrap_or_else(|e| {
    eprintln!("{e}");
    std::process::exit(2);
});
let listener = perk::dev::listener(&config.server.addr).await.expect("bind");
let app = perk::App::new(generated::manifest(), state).configure(&config);
```

Builder calls such as `.secure_cookies(..)`, `.login_path(..)` and `.session_store(..)` win over the file, whether they come before or after `configure`. Apps made by `perk new` already do all of this; see the [CLI page](/docs/cli/#the-app-s-own-serve-and-build).

`perk::Config::load(dir)` reads a crate directory's file at run time instead, and `perk::Config::parse(text, origin)` parses text.

## Environment overrides

When the app starts, environment variables named `PERK_<SECTION>_<KEY>` override `[server]` and `[sessions]`, so a deploy does not need to edit the file:

| Variable | Overrides |
| --- | --- |
| `PERK_SERVER_ADDR` | `[server] addr` |
| `PERK_SERVER_SECURE_COOKIES` | `[server] secure_cookies` (`true`, `false`, `1` or `0`) |
| `PERK_SERVER_LOGIN_PATH` | `[server] login_path` |
| `PERK_SESSIONS_STORE` | `[sessions] store` |
| `PERK_SESSIONS_PATH` | `[sessions] path` |
| `PERK_SESSIONS_URL` | `[sessions] url` |
| `PERK_SESSIONS_IDLE_MINUTES` | `[sessions] idle_minutes` |
| `PERK_CONFIG` | reads this whole file instead of the built-in one |

A bad value is an error that names the variable, such as `PERK_SESSIONS_STORE=redis`. The `perk` command applies the same overrides when it picks an address. `[build]` has no overrides; change the file and rebuild.

## Where the schema lives

The `perk-config` crate holds the schema, shared by the compiler, the runtime and the CLI without either depending on the other. `perk::Config` and `perk_compiler::FileConfig` are its `Config`.
