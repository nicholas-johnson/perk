# Assets, deployment and server APIs

[Roadmap](README.md) · [P8 assets](p8-assets-and-performance.md) · [P10 deployment and endpoints](p10-application-architecture.md)

Prioritise improvements that reduce what a browser downloads and keep deployment simple. Preserve the existing [static export and Rust server](../site/src/routes/docs/deployment.md) workflows.

## 1. Build-time assets

- [x] Resolve imported assets at build time, hash their contents and rewrite references using the configured base path. Keep existing public file URLs stable.
- [x] Generate responsive image widths, modern formats and a fallback. Emit dimensions and source candidates in HTML. Require no image selection script.
- [x] Test the same image on two routes, a subdirectory deployment and a clean rebuild. Verify equivalent outputs share a file and changed content gets a new URL.

See [imported assets](../site/src/routes/docs/project-structure.md#imported-assets), the [clean build tests](../crates/perk-compiler/src/assets.rs) and the [static page fixture](../examples/test-pages/src/routes/static.perk).

## 2. Deployment

For a static export, deploy the entire output of `perk build`, including `_perk/assets`, public files, generated data and any `404.html`. Serve directory indexes and preserve the configured base. For a service, deploy the compiled Rust executable and application configuration. Assets are embedded. Forward the original Host header (`ProxyPreserveHost On` in Apache) so same-origin form checks succeed. Disable proxy buffering for streamed pages.

Enable `service_worker = true` under `[build]` to precache generated assets. It defaults off. Use HTTPS or localhost and serve `perk-sw.js` at the deployment root with revalidation. The registration script resolves the worker relative to its own URL. The worker fetches only versioned assets without credentials, rejects redirects and private or no-store responses, and verifies SHA-256 before storing bytes. Pages, data, ordinary public files, commands and query variants bypass it. This gives offline access to assets only.

A change to the asset list, contents or worker code changes its version. The browser checks for updates and dispatches `perk:update` on window when a new worker is waiting. The app can prompt users to finish editing and close old tabs. Activation removes older caches for this scope. Deploy new files before updating the worker and keep previous hashed files available for open tabs.

Run `cargo build --locked -p hello -p account-demo -p architecture-demo` followed by `node examples/architecture/tests/deployment.cjs` with Playwright Core, Chrome and Apache available. The harness runs the binaries with an empty PATH. It checks the static export, direct visits, a no-script POST and redirect, error pages, immutable caching, reactive filters, managed navigation with a worker, subdirectory registration, update notifications, cache cleanup and offline exclusions. Node is used only by the browser test driver.

## 3. Rust endpoints

Place [`+server.rs`](../examples/architecture/src/routes/api/status/+server.rs) in a fixed route directory. Public async functions named `get`, `head`, `post`, `put`, `patch`, `delete` or `options` use axum extractors and responses. `State<Arc<crate::AppState>>` shares application state. These are raw HTTP handlers. Provide authorization and CSRF protection as needed, or use Perk actions for session-backed forms.

The compiler checks overlapping pages (including dynamic patterns), public files, literal registrations, reserved paths and static-only builds. Startup checks computed registrations. Unsupported methods return 405 and an unknown URL follows the normal page fallback. Applications constructing `Manifest` manually need `endpoints: vec![]`. Generated manifests include it automatically.

For dynamic paths and middleware, extend the router from `App::into_router()` with axum routes and tower layers. See the [runtime API](../site/src/routes/docs/runtime-api.md).
