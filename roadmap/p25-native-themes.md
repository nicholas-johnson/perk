# P25 · Named native themes and typography

[Roadmap](README.md) · Fictionite · [Released in 0.16.0](../site/src/routes/docs/native-screens.md#named-themes) · [Responsive layouts](p16-responsive-layouts.md)

Define light and dark colours, font families and base sizes under `[native.themes.name]`. A screen can change its `theme` from local state. Both the [built-in style roles](../site/src/routes/docs/native-screens.md#style) and custom controls use the selected palette and typography. The initial font choices are system, sans, serif and monospace.

## Acceptance checks

- Put a heading, an editable field, a button and a custom rating control on one screen. Switch themes with a draft in progress. Check that all four controls update together and the draft and focus survive.
- On iPhone and Android, check foreground and background contrast in light and dark mode, including disabled controls. Increase Dynamic Type and Android font scale and verify that labels wrap and controls remain usable.
- Build an app with no named themes and compare its colours and type with the existing defaults.
