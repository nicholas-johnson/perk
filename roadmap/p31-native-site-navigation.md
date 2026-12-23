# P31 · Opening a native route on another site

[Roadmap](README.md) · Fictionite · [Released in 0.16.0](../site/src/routes/docs/native-screens.md#tabs-and-platform-integrations) · [Site selection](native-delivery.md#selecting-a-site)

Use `perk:visit/host/path` for a temporary visit and `perk:host/host` to change the saved home. Both clients check the exact host against `link_hosts` and resolve the native route before visiting. A button can ask for confirmation with `confirmLeave={dirty}`. Pending writes and existing leave guards also apply. The destination loads through the configured server. External links still open in the browser.

## Acceptance checks

- Follow a moved story from site A to site B. On cancellation, preserve A's draft, site and navigation stack. On acceptance, load the story under B without showing A's private data. Relaunch and verify that A remains home.
- Reject an unlisted host and a path containing another authority without changing the selection or sending a request. Open an external URL in the browser and verify that site selection stays unchanged.
