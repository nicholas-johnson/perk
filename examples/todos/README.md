# Todos

A to-do list. Adding, completing and deleting use ordinary form posts. Filter links change the query string. The page works with JavaScript turned off and ships no page module.

The [web page](src/routes/index.perk) uses `class:on` and `class:done` to style each task from its `done` flag. The [native screen](src/routes/index.native.perk) reads the same flag and binds the new task field to a local draft with `bind:value`.

Each browser gets its own list, kept in memory for this process. Restarting the server clears it.

```bash
cargo run -p todos
```

Open http://127.0.0.1:3011. `cargo test -p todos` drives the forms through the router.

## Try the phone and test the forms

With the server running, use `cargo run -p perk-cli -- native run ios -p todos --no-dev` from the workspace root or substitute `android`. Try adding a task in one session. The other list should stay empty.

After [test setup](../tests), run `node examples/tests/run.cjs --app todos`. The [shared scenario](tests/shared/tasks.test.yaml) completes and clears a task. A [browser test](tests/browser/filters.spec.ts) checks Open and Done with scripts disabled.
