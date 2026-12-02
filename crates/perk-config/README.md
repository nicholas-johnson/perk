# perk-config

The `perk.toml` schema for [Perk](https://rust-kit.com), shared by the
compiler, the runtime and the `perk` command so they read the same settings
the same way: build options such as CSS scoping and Tailwind, server address
and cookie settings, and the session store, with `PERK_*` environment
variables overriding the file.

You don't normally depend on this crate directly; the
[`perk`](https://crates.io/crates/perk) runtime and
[`perk-compiler`](https://crates.io/crates/perk-compiler) re-use it.

- Configuration reference: <https://rust-kit.com/docs/configuration/>
- Source: <https://github.com/nicholas-johnson/rust-kit>

Licensed under either of MIT or Apache-2.0, at your option.
