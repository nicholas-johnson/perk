# Assets, deployment and server APIs

[Roadmap](README.md) · Independent of browser reactivity

Prioritise improvements that reduce what a browser downloads and keep deployment simple. Preserve the existing [static export and Rust server](../site/src/routes/docs/deployment.md) workflows.

## 1. Build-time assets

- [ ] Resolve imported assets at build time, hash their contents and rewrite references using the configured base path. Keep existing public file URLs stable.
- [ ] Generate responsive image widths, modern formats and a fallback. Emit dimensions and source candidates in HTML. Require no image selection script.
- [ ] Test the same image on two routes, a subdirectory deployment and a clean rebuild. Verify equivalent outputs share a file and changed content gets a new URL.

## 2. Deployment

Run one sample as a static export and another as a compiled Rust service behind a reverse proxy. Check direct visits, immutable assets, error pages and form redirects. Document the required files for each. A provider-specific adapter is useful only when it can serve one of those outputs without a JavaScript server.

Keep offline caching, service workers and deployment update checks opt-in. Start with a generated list of public, versioned assets. Exclude authenticated HTML and personalised data. Confirm an ordinary page receives no registration code.

## 3. Rust endpoints

Document the existing [runtime API](../site/src/routes/docs/runtime-api.md) and how to extend the axum router for additional methods, middleware and rewrites. Collect examples before introducing conventions for colocated endpoints.

If an endpoint convention is added, compile handlers into Rust, diagnose conflicts with pages and actions during the build, and test method dispatch and fallback behaviour. The static build should clearly identify anything that requires a running server.
