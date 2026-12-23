# P28 · Native data refresh and privacy

[Roadmap](README.md) · Fictionite · [Released in 0.16.0](../site/src/routes/docs/native-screens.md#profiles-commands-and-refresh) · [Structured action results](p27-native-action-results.md)

`Button refresh` names a screen source. `invalidate` on a command refreshes the source after success. A source can report its `status`, request `poll` in seconds and use `hideStale` to remove old data on refresh or failure. Polling pauses while covered or in the background. The [credit demo](../examples/native-controls/src/routes/shared.native.perk) keeps its spend button inside the protected balance source.

## Acceptance checks

- Refresh a balance after a write. Count requests and verify that the unrelated catalogue stays loaded. Ignore a response started before invalidation.
- Fail a balance refresh in a synthetic credit account. Hide the old balance and keep spending disabled until a fresh balance arrives for the active profile. The app enforces the spending rule on the server too.
- Switch tabs, background the app and return. Verify zero polls while hidden, one polling schedule on return and no overlapping requests.
