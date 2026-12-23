# P26 · Native requests and private state

[Roadmap](README.md) · Fictionite · [Released in 0.16.0](../site/src/routes/docs/native-screens.md#profiles-commands-and-refresh) · [Typed request state](p19-request-scoped-state.md)

`Button profile` replaces private screens across all tabs and changes the identity used by the native clients. The clients track a generation to discard replies from earlier visits to the same profile. The [preference](../site/src/routes/docs/native-screens.md#preferences-and-background-saves) and download stores also use the selected profile.

Call `ctx.require_profile("active")?` on protected routes to compare the expected profile with the active value in the authenticated session. Each app still authorises resource access and commits changes under the verified identity.

## Acceptance checks

- Switch from profile A to B with the same token. Reopen a hidden tab and verify that A's data and draft are gone. Switch back to A and deliver delayed data, a redirect and a 401 from the first visit. None may update the screen, navigate or sign out the current profile.
- Send a missing or mismatched expectation to a protected endpoint. Verify that no private data is returned and no write occurs. Existing endpoints without the check keep working.
