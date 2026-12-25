# Hello

A one-page Perk site: a greeting you can edit, and a counter.

Rust prerenders “Hello, world.” and a count of zero. The [web page](src/routes/index.perk) uses TypeScript to declare the name and count. Try typing a name, incrementing the count and pressing Reset.

The [native screen](src/routes/index.native.perk) uses the same `bind:value` and `$derived` expressions. The name field updates the greeting, and `atZero` controls the counter hint and disables both Decrease and Reset. From this directory, run `perk native run ios` or `perk native run android` with the corresponding platform tools installed.

```bash
cargo run -p hello
```

Open http://127.0.0.1:3010. `cargo test -p hello` checks the HTML the server sends.

## Test the same interactions on three platforms

From the workspace root, follow [test setup](../tests) and run `node examples/tests/run.cjs --app hello`. The [shared scenario](tests/shared/greeting.test.yaml) changes the name, clears it and checks the counter at zero. The browser uses “Increase” and “Decrease”. The native screen uses “One more” and “One less”. The scenario maps the labels without duplicating the steps.
