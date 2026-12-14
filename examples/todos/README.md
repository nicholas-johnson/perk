# Todos

A to-do list. Adding, completing, filtering and deleting are ordinary form posts, so the page works with JavaScript turned off and ships no page module.

Each browser gets its own list, kept in memory for this process. Restarting the server clears it.

```bash
cargo run -p todos
```

Open http://127.0.0.1:3011. `cargo test -p todos` drives the forms through the router.
