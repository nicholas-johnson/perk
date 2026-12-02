# perk-compiler

The page compiler for [Perk](https://rust-kit.com). It reads `.perk` page,
layout and component files and writes a native Rust render function for each
page plus a small browser module for the interactive parts. It checks
templates and expressions at build time and reports errors with file, line,
column and a help line.

You call it from your app's `build.rs`:

```toml
[build-dependencies]
perk-compiler = "0.1"
```

```rust
// build.rs: compiles src/routes, with the [build] settings in perk.toml.
fn main() {
    perk_compiler::build_script();
}
```

Then include the generated code in your crate, next to the
[`perk`](https://crates.io/crates/perk) runtime:

```rust
include!(concat!(env!("OUT_DIR"), "/perk_generated.rs"));
```

 `perk new` (from [`perk-cli`](https://crates.io/crates/perk-cli)) sets
all of this up.

- Compiler API: <https://rust-kit.com/docs/compiler-api/>
- How it works: <https://rust-kit.com/docs/how-it-works/>
- Source: <https://github.com/nicholas-johnson/rust-kit>

Licensed under either of MIT or Apache-2.0, at your option.
