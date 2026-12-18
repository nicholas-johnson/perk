# P20 · Route guards and route-level middleware

[Roadmap](README.md) · Released in Perk 0.11 · Fictionite priority P0 · [Typed request-scoped state](p19-request-scoped-state.md)

Register `App::guard` and `App::route_middleware` on compiled route patterns. Parent checks run before child checks. The shared `MatchedRoute` exposes decoded parameters, query pairs, the selected layout chain and the data endpoint. Keep resource-level authorisation in application services.

See the [runtime API](../site/src/routes/docs/runtime-api.md#route-guards-and-middleware) and [router tests](../crates/perk/tests/route_guards.rs). Run `cargo test -p perk --test route_guards`.

## Acceptance checks

- Run parent and child guards before loading protected layout or page data. Apply the same checks to direct HTML visits and data requests.
- Exercise typed outcomes on a dashboard route. Allow the owner, redirect guests to login while preserving relevant query parameters, and let the application choose a 403 or a concealed 404 for other viewers.
- Count resolver calls and verify that denied and redirected requests load no protected data.
