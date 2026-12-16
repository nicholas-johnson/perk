# Todos

A to-do list. Adding, completing and deleting use ordinary form posts. Filter links change the query string. The page works with JavaScript turned off and ships no page module.

The [web page](src/routes/index.perk) uses `class:on` and `class:done` to style each task from its `done` flag. The [native screen](src/routes/index.native.perk) reads the same flag and binds the new task field to a local draft with `bind:value`.

Each browser gets its own list, kept in memory for this process. Restarting the server clears it.

```bash
cargo run -p todos
```

Open http://127.0.0.1:3011. `cargo test -p todos` drives the forms through the router.
