# P18 · 1.0 stability

[Roadmap](README.md) · Planned after [P17](p17-native-desktop.md) and [P17.1](p17-1-production-readiness.md)

Define the compatibility policy for templates, public Rust APIs, generated code, CLI flags, configuration and native protocols. Identify experimental features and publish deprecation and migration procedures before freezing the 1.0 surface.

## Acceptance checks

- Upgrade representative applications from supported pre-1.0 releases using only the migration guide. Test clean installs and locked builds.
- Run old-client and new-server compatibility tests, including version rejection, rollback and stored data. Document which components must be upgraded together.
- Verify packaged crates, example projects, documentation links and web and native release builds against the same release candidate. Resolve or explicitly document remaining compatibility risks.
