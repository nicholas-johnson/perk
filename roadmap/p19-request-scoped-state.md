# P19 · Typed request-scoped state

[Roadmap](README.md) · Released in Perk 0.11 · Fictionite priority P0 · [Server APIs](platform.md#3-rust-endpoints)

Axum middleware can supply typed values once per request. Register private values with `App::request_extension::<Viewer>()` and public values with `App::public_request_extension::<Site>()`. Resolvers and actions borrow them through `ctx.extension::<T>()?`. See the [runtime API](../site/src/routes/docs/runtime-api.md#typed-request-extensions) and [router tests](../crates/perk/tests/request_extensions.rs). [Route guards](p20-route-guards.md) remain a separate milestone.

Run `cargo test -p perk --test request_extensions`.

## Acceptance checks

- Have middleware resolve a viewer and site once per request. Read both by type without global or task-local state.
- Run concurrent requests for different viewers and sites. Verify that each sees only its own values and that a missing extension produces a clear error.
- Verify that reading a personalised extension prevents shared caching of both HTML and data responses. Keep public pages cacheable.
