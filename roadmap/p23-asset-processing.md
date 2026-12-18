# P23 · Optional asset processing

[Roadmap](README.md) · Proposed by Fictionite (P2) · [Browser module lifecycle](p22-browser-module-lifecycle.md)

Extend the [existing asset build](platform.md#1-build-time-assets) with configurable hooks for tools such as Tailwind and esbuild. Discover browser modules, track dependencies for development rebuilds and record fingerprinted outputs in an asset manifest.

## Acceptance checks

- Add a class in a newly imported browser module. Verify that development CSS updates without editing a scan list and that a production build references the new fingerprinted asset.
- Build an app with no hooks configured using the existing toolchain without Node.
