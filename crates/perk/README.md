# perk

The runtime for [Perk](https://rust-kit.com), a small web framework: pages are
written as a template, a script and a stylesheet, compiled to a native Rust
renderer plus just enough browser JavaScript. The server sends HTML that reads
correctly before any JavaScript runs.

This crate provides what the compiled pages run on: `App` (an axum router with
prerendering and `App::build` for static output), `RequestContext`, form
actions, sessions with rotation and in-memory, file or Redis stores (the `redis` feature), automatic CSRF
tokens, typed errors, and the JavaScript value semantics the templates use.

Most apps start with the `perk` command:

```bash
cargo install perk-cli
perk new my-app
cd my-app && perk dev
```

Or add it by hand, with the compiler as a build dependency:

```toml
[dependencies]
perk = "0.1"

[build-dependencies]
perk-compiler = "0.1"
```

- Docs and tutorials: <https://rust-kit.com>
- Runtime API: <https://rust-kit.com/docs/runtime-api/>
- Source: <https://github.com/nicholas-johnson/rust-kit>

Perk is at its first milestone (0.1). The [roadmap](https://rust-kit.com/docs/roadmap/)
lists what is not built yet, and 0.x releases may change the API.

Licensed under either of MIT or Apache-2.0, at your option.
