# P17.1 · Production readiness

[Roadmap](README.md) · Planned after [P17](p17-native-desktop.md)

Audit security defaults, accessibility and performance on the [supported deployment paths](platform.md). Add a demo with a real HTTP client and a local test service that can reproduce slow responses and failures.

## Acceptance checks

- Verify session rotation, CSRF, upload limits, redaction, public caches and sign-out across tabs and identities.
- Load-test a Rust service behind a proxy. Record throughput, tail latency, memory and cancellation under upstream failures. Publish the fixture, environment and commands. Recheck static output under a base path.
- Check keyboard navigation, focus, announcements, screen readers and reduced motion on representative web and native flows. Track regressions alongside browser budgets.
