# P4. Improve routing and opt-in navigation

[Roadmap](README.md) · [Previous milestone](p3-forms-and-data.md) · [Next milestone](p5-advanced-features.md)

Ship route groups, layout resets, parameter matchers, nested error pages and trailing-slash policy in the Rust router and compiler. These can ship independently of P2 and P3. Keep URL matching consistent across SSR, prerendering and native deep links.

For pages that opt into navigation, first handle head and stylesheet updates, teardown, back and forward, scroll, focus and screen-reader announcements. Then add `goto`, navigation guards, reactive route state and intent-based preloading. Leave snapshots and shallow routing until the core navigation behaviour is reliable.

**Done when** a direct visit and a client navigation produce the same page, title and styles. A slow response cannot replace a newer navigation. A route using ordinary links pays zero navigation JS.

## Two independent work items

1. **Route compiler.** Extend [route discovery](../crates/perk-compiler/src/route.rs) first. Specify precedence for static, matched, optional and rest segments. Diagnose collisions introduced by groups or optional segments with both source locations. Exercise generated URLs in the prerender crawler.
2. **Browser navigation.** Build on [the existing outlet swap](../crates/perk-compiler/src/runtime.js). Keep the browser in charge of external links, downloads, modified clicks and ordinary fragment links. Fall back to a full visit when the next page cannot be safely activated.

## Browser checks

- [ ] Navigate A → B → A with different layouts, styles and titles. Check listeners run once and navigation is announced.
- [ ] Start a slow visit to B and immediately choose C. Only C may update history and the document.
- [ ] Cancel a visit with an unsaved draft. Check the URL and current input remain intact.
- [ ] Repeat with scripts disabled. Verify every destination remains directly accessible.
- [ ] Confirm preload requests are read-only, respect the active session and never trigger form actions.
