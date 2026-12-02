# {{name}}

A [Rust-kit](https://rust-kit.com) application.

```bash
rustkit dev      # run on http://127.0.0.1:3000, rebuilding and reloading on save
rustkit check    # compile every page and report errors
rustkit routes   # list routes and the JS and CSS each ships
cargo test       # check what the server sends
rustkit build    # prerender into dist/
rustkit serve    # run a release build
```

```text
rustkit.toml          settings: CSS scoping, Tailwind, address, sessions
build.rs              compiles src/routes into Rust and JavaScript
src/lib.rs            AppState and the app
src/main.rs           `serve [addr]` and `build [dir]`, using rustkit.toml
src/sources.rs        data-source resolvers, imported by pages from "$sources";
                      each page that loads one also answers {page}/__data.json
src/routes/*.rk       one page per file; layout.rk wraps the pages in its folder
src/lib/*.rk          components, imported from "$lib/Name.rk"
tests/pages.rs        requests against the real router
```

Add more with `rustkit add page about`, `rustkit add page blog/[slug]`,
`rustkit add layout blog` and `rustkit add component Button`.

`rustkit.toml` is built into the app. When deploying, override its `[server]`
and `[sessions]` keys with environment variables instead of editing it:
`RUSTKIT_SERVER_ADDR=0.0.0.0:8080`, `RUSTKIT_SERVER_SECURE_COOKIES=true`,
`RUSTKIT_SESSIONS_PATH=/var/lib/{{name}}/sessions.json`.
