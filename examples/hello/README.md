# Hello

A one-page Perk site: a greeting you can edit, and a counter.

Rust renders the first frame, including "Hello, world." and a count of zero. The page script keeps `name` and `count` in the browser, so typing and clicking update the page without another request.

```bash
cargo run -p hello
```

Open http://127.0.0.1:3010. `cargo test -p hello` checks the HTML the server sends.
