# P21 · Persistent layout lifecycle

[Roadmap](README.md) · Released in Perk 0.11 · Fictionite priority P1 · [Persistent layouts and history](navigation-history.md)

## Narration prototype

The first prototype kept a player in `layoutCache("narrator")` and subscribed from `afterNavigate`. The same player handled one event per chapter. After leaving the reader, the window listener still handled a third event. Clearing the Map released the cache entry but left the subscription active. Page cleanup would stop playback on every chapter change.

## Implementation

The [reader layout](../examples/navigation/src/routes/listen/layout.perk) uses `onLayoutMount` to own the speech player and its Escape listener. The page owns the arrow keys. Perk [mounts the player once](../crates/perk-compiler/src/layout-lifecycle.js) and uses the [existing region comparison](../crates/perk-compiler/src/navigation-history.js) to decide when to abort and clean up. See the [API guide](../site/src/routes/docs/pages-and-routes.md#persistent-layouts-and-history).

Open `/listen/1` in the navigation demo and start reading aloud. Move to chapter two while the first passage is playing. The [Chromium suite](../examples/navigation/tests/navigation.cjs) substitutes a controlled speech engine so it can check event order independently of voice availability. Run it with the [navigation test instructions](navigation-history.md#verification).

## Acceptance checks

- Navigate between chapters sharing a layout. Keep playback and a single subscription alive while page-specific effects restart.
- When the layout disappears or the identity changes, abort outstanding work and run cleanup exactly once. Verify the next viewer gets a fresh player.
