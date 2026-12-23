# P29 · Native forms from server data

[Roadmap](README.md) · Fictionite · [Released in 0.16.0](../site/src/routes/docs/native-screens.md#profiles-commands-and-refresh) · [Native action results](p27-native-action-results.md)

A bound `TextField` accepts `record` and `initial` to seed an edit once per record. A refresh preserves the draft and a [profile change](p26-native-identity.md) clears it. Use `focus`, `onfocus` and `error` for validation. A block of [state assignments](../site/src/routes/docs/native-screens.md#a-press-and-typing) updates related fields together.

## Acceptance checks

- Open an address, edit the street and refresh the source. Preserve the draft and cursor position. Return field errors from a save, focus the first invalid field and make its message available to screen readers.
- Change the country and clear the region together. No resolver or validator should see the new country with the previous region.
- Open a second record and verify it has its own values. Switch profiles with the same record ID. Clear the previous profile's draft, focus and errors before displaying the new data.
