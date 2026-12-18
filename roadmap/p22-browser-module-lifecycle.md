# P22 · Browser module lifecycle

[Roadmap](README.md) · Proposed by Fictionite (P1) · [Persistent layout lifecycle](p21-persistent-layout-lifecycle.md)

Explore a common contract for dynamically imported browser modules. Mount a module when its selector matches, pass the root, an abort signal and a navigation helper, and let it return a cleanup function.

## Acceptance checks

- Load comments only on pages with a comments region. Cancel navigation during import and verify that a late import cannot mount on a stale page.
- Check cleanup on navigation and document departure. Restore from the back-forward cache with exactly one working set of listeners.
