# P27 · Structured native action results

[Roadmap](README.md) · Fictionite · [Released in 0.16.0](../site/src/routes/docs/native-screens.md#profiles-commands-and-refresh) · [Native identity](p26-native-identity.md)

`Button command` submits JSON to [`App::command`](../site/src/routes/docs/runtime-api.md#app) and places the structured response into the state named by `result`. Field errors, conflicts and pending or unknown outcomes can be handled in place. Existing [form actions](../site/src/routes/docs/form-actions.md#a-phone-client) still handle tokens and redirects.

The [demo](../examples/native-controls/src/sources.rs) checks the original operation ID after a lost reply. The app owns durable receipts, duplicate detection and the decision to allow another attempt.

## Acceptance checks

- Show the saved record without navigating. Return a field error and a revision conflict separately and preserve the draft in both cases.
- Spend one synthetic credit, commit the write and drop the response. Keep a second spend disabled while the receipt is pending or unknown. Look up the original ID and show the confirmed result with exactly one debit.
- Exercise ordinary HTML, enhanced and native form submissions against the same Rust action. Preserve validation, sign-in and redirects.
