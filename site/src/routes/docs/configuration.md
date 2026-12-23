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
# upload_limit = 33554432            # form body, in bytes; default 8 MiB

[sessions]
store = "memory"                     # or "file"
path = "sessions.json"               # the file for store = "file"
# url = "redis://127.0.0.1/"         # the server for store = "redis"
# idle_minutes = 720                 # sign out after this long idle

[native]
# name = "Todos"                     # under the icon; default: the package name
# id = "com.example.todos"           # the app's id in both stores
version = "1.0.0"                    # what the stores show
build = 1                            # counts up with every upload
# server = "https://example.com"     # where a released app finds this server
# icon = "icon.png"                  # 1024 by 1024
# accent = "#0f6e56"                 # buttons and links
# min_version = "1.0.0"              # the oldest app this server answers
# apple_team = "ABCDE12345"          # the Apple Developer team that signs
# android_keystore = "upload.jks"    # holds the Android upload key
android_key_alias = "upload"         # the key's name in that keystore
```

### `[build]`

| Key | Default | Meaning |
| --- | --- | --- |
| `css_scope` | `true` | Scope each `<style>` block to the file that wrote it. See [Styling](/docs/styling/#turning-scoping-off). |
| `tailwind` | `false` | Generate one app-wide [Tailwind](/docs/styling/) stylesheet. `Build::new().tailwind()` in `build.rs` turns it on too. |
| `tailwind_input` | `src/tailwind.css` if it exists | Tailwind's input stylesheet, relative to the crate root. Without one, the build imports all of Tailwind and scans `src/routes` and `src/lib`. |
| `module_command` | absent | Optional [browser module bundler](/docs/styling/#browser-module-assets). Supply an executable and arguments with a separate `{entry}` placeholder. |
| `asset_inputs` | `[]` | Extra files or directories that should rerun the configured asset tools when changed. |
| `dist` | `dist` | Where `perk build` (and the app's own `build`) writes prerendered pages and assets. |
| `output` | `"server"` | `"static"` prerenders every page and makes anything that needs a server an error. See [A static site](/docs/prerendering/#a-static-site). |
| `base` | absent | How `App::build` writes root paths such as `/guide` and `/_perk/assets/…`. Absent leaves them, which is what `perk serve` uses. `"/docs"` prefixes them. `""` makes each URL relative to its page, so one `dist/` works at `/` and in a subdirectory. See [Deployment](/docs/deployment/#optional-export-static-files). |

Perk 0.15 added `module_command` and `asset_inputs`. Existing TOML files need no edits. If you construct `perk_config::BuildConfig` with a Rust struct literal, include `..Default::default()` or set the two new fields to `None` and `vec![]` respectively.

`build.rs` reruns when the file changes. Options set in code with `perk_compiler::Build` win over the file.

### `[server]`

| Key | Default | Meaning |
| --- | --- | --- |
| `addr` | `127.0.0.1:3000` | Where the app's `serve`, `perk serve` and `perk dev` listen. A command-line address wins. |
| `secure_cookies` | unset | Whether the session cookie carries `Secure`. Unset, the app decides: `App` defaults to on, and the `serve` that `perk new` writes turns it off on a loopback address, where browsers use plain `http://`. |
| `login_path` | `/login` | Where a page or source that returns `Error::Unauthorized` redirects. |
| `upload_limit` | `8388608` | Maximum form body, text and files together, in bytes (8 MiB). `App::upload_limit` sets the same number. A `command` body stays at 1 MiB. |

### `[sessions]`

| Key | Default | Meaning |
| --- | --- | --- |
| `store` | `memory` | `memory` forgets every session when the process exits. `file` saves them to `path`, so a restart keeps everyone signed in. `redis` keeps them at `url`, so several processes share them; it needs the `perk` crate's `redis` feature. See [Sessions](/docs/sessions/). |
| `path` | `sessions.json` | The session file, relative to the working directory. |
| `url` | none | The Redis server for `store = "redis"`, such as `redis://127.0.0.1/`. Required with that store. |
| `idle_minutes` | 720 | Signs a visitor out after this many minutes without a request, on any store. |

`store = "redis"` without `url`, or in a build without the `redis` feature, stops the app at start-up with an error that says which.

Under `perk dev`, sessions always live in `target/perk-dev/<package>/sessions.json`, so a rebuild does not sign you out.

### `[native]`

The phone app that [`perk native`](/docs/cli/#perk-native) builds from the app's [`.native.perk` screens](/docs/native-screens/). An app without screens ignores the section.

| Key | Default | Meaning |
| --- | --- | --- |
| `name` | the package name, capitalised | The name under the app's icon. |
| `id` | `dev.perk.<package>` for `perk native run` | The bundle identifier on macOS and iOS and the application id on Android, such as `com.example.todos`. `perk native build` requires it. It cannot change once the app is published. |
| `version` | `1.0.0` | The version the stores show: one to three numbers joined by dots. The app sends it as `Perk-App-Version`. |
| `build` | 1 | A whole number that goes up with every upload to a store. |
| `server` | none | Where a released app finds this server: `https://example.com`, with no path. `perk native build` requires it, and requires `https`. A debug app uses `[server] addr` on the machine that built it. |
| `icon` | none | The app's icon: a PNG of 1024 by 1024, relative to the crate root. The App Store requires one, without transparency. macOS accepts transparency and defaults to the Perk logo. |
| `ios_support`, `android_support` | `[]` | Swift and Kotlin helper filenames under `native/ios` and `native/android`. Use plain filenames with the corresponding extension. |
| `themes` | none | Named colour and text roles for [native screens](/docs/native-screens/#named-themes). |
| `accent` | the platform's own | The colour of buttons, links and `color: accent`, as `#rrggbb`. |
| `min_version` | none | The oldest app the running server answers. An older one is told to update. See [Native screens](/docs/native-screens/#turning-old-apps-away). |
| `apple_team` | none | The ten-character Team ID of the Apple Developer account that signs `perk native build ios`. |
| `android_keystore` | none | The keystore that holds the Android upload key, relative to the crate root. Keep it out of version control. |
| `android_key_alias` | `upload` | The key's name in that keystore. |

There is no key for the keystore's password. `perk native build android` reads it from `PERK_ANDROID_KEYSTORE_PASSWORD`, and a key's own password from `PERK_ANDROID_KEY_PASSWORD`, so neither is ever in a file.

For example, add the support lists to `[native]` and a table for each theme.

```toml
[native]
ios_support = ["RatingLabel.swift"]
android_support = ["RatingLabel.kt"]

[native.themes.paper]
light = { surface = "#fff8ee", primary = "#241c12", accent = "#644201" }
dark = { surface = "#211d15", primary = "#fff4db", accent = "#ffd98a" }
fonts = { heading = "serif" }
sizes = { heading = 26, body = 18 }
```

Colours accept `#rgb` or `#rrggbb` for `primary`, `secondary`, `accent`, `danger`, `success`, `inverse`, `surface` and `raised`. Set `title`, `heading`, `body` and `caption` to a platform family (`system`, `sans`, `serif` or `monospace`) and a base size from 1 to 256. Text follows system scaling. Unspecified roles retain platform defaults.

Perk 0.16 adds `ios_support`, `android_support` and `themes` to `perk_config::NativeConfig`. If you initialise that struct in Rust, use `..Default::default()` for the new fields or supply empty lists and an empty map.

### `[native.breakpoints]`

Set the minimum window widths for [responsive native layouts](/docs/native-screens/#responsive-layouts) in the app's `perk.toml`. Widths are whole points on iOS and dp on Android. The defaults are `medium = 600` and `expanded = 840`. You can override either one or both.

```toml
[native.breakpoints]
medium = 640
expanded = 1024
```

Both values must be positive integers up to 65535, with `medium` smaller than `expanded`. In this example, a 620-wide window stays compact. At 640, `SplitView` can show both panes and `@medium` rules apply. At 1024, `@expanded` rules also apply. Rebuild the native app after changing these settings.

## Errors

An unknown section or key, or a value of the wrong type, fails the build with the file, line, column and key:

```text
error: perk.toml:3:1: unknown key `port` in [server], expected one of `addr`, `secure_cookies`, `login_path`, `upload_limit`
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

Builder calls such as `.secure_cookies(..)`, `.login_path(..)`, `.upload_limit(..)` and `.session_store(..)` win over the file, whether they come before or after `configure`. Apps made by `perk new` already do all of this; see the [CLI page](/docs/cli/#the-app-s-own-serve-and-build).

`perk::Config::load(dir)` reads a crate directory's file at run time instead, and `perk::Config::parse(text, origin)` parses text.

## Environment overrides

When the app starts, environment variables named `PERK_<SECTION>_<KEY>` override `[server]`, `[sessions]` and `[native]`, so a deploy does not need to edit the file:

| Variable | Overrides |
| --- | --- |
| `PERK_SERVER_ADDR` | `[server] addr` |
| `PERK_SERVER_SECURE_COOKIES` | `[server] secure_cookies` (`true`, `false`, `1` or `0`) |
| `PERK_SERVER_LOGIN_PATH` | `[server] login_path` |
| `PERK_SERVER_UPLOAD_LIMIT` | `[server] upload_limit`, in bytes |
| `PERK_SESSIONS_STORE` | `[sessions] store` |
| `PERK_SESSIONS_PATH` | `[sessions] path` |
| `PERK_SESSIONS_URL` | `[sessions] url` |
| `PERK_SESSIONS_IDLE_MINUTES` | `[sessions] idle_minutes` |
| `PERK_NATIVE_MIN_VERSION` | `[native] min_version`, to turn old apps away without a rebuild |
| `PERK_NATIVE_<KEY>` | scalar `[native]` keys such as `PERK_NATIVE_BUILD=42` in CI. Set nested breakpoints in `perk.toml` at build time. |
| `PERK_CONFIG` | reads this whole file instead of the built-in one |

A bad value is an error that names the variable, such as `PERK_SESSIONS_STORE=redis`. The `perk` command applies the same overrides when it picks an address. `[build]` has no overrides; change the file and rebuild.

## Where the schema lives

The `perk-config` crate holds the schema, shared by the compiler, the runtime and the CLI without either depending on the other. `perk::Config` and `perk_compiler::FileConfig` are its `Config`.
