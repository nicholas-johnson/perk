# P22 · Browser module lifecycle

[Roadmap](README.md) · Implemented in development · Fictionite priority P1 · [Persistent layout lifecycle](p21-persistent-layout-lifecycle.md)

The [discussion layout](../examples/navigation/src/routes/discussion/layout.perk) registers `useModule("./reader-comments.js", { when: "[data-comments]" })`. The [comments module](../examples/navigation/public/reader-comments.js) loads on chapter one. Chapter two has no comments and skips the import.

The [browser helper](../crates/perk-compiler/src/module-lifecycle.js) tracks the first matching root for each registration. It cancels stale mounts, aborts listeners and calls cleanup when the root changes or the page leaves. A restored document starts again with a fresh signal. See [Browser modules](../site/src/routes/docs/state-and-events.md#browser-modules).

Run the [Chromium navigation suite](navigation-history.md#verification). It holds an import across a visit, removes and restores the selector, delays an asynchronous cleanup result and dispatches page transition events to check back-forward cache behaviour.

## Acceptance checks

- Load comments only on pages with a comments region. Cancel navigation during import and verify that a late import cannot mount on a stale page.
- Check cleanup on navigation and document departure. Restore from the back-forward cache with exactly one working set of listeners.
