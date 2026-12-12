# Hello

A one-page Perk site: a greeting you can edit, and a counter.

Rust renders the first frame, including "Hello, world." and a count of zero. The page script keeps `name` and `count` in the browser, so typing and clicking update the page without another request.

`index.native.perk` is the same route as a phone screen: the greeting, the name field, and the counter, emitted as a widget document. A phone shell that draws those widgets is not part of this release.

```bash
cargo run -p hello
```

Open http://127.0.0.1:3010. `cargo test -p hello` checks the HTML the server sends.
