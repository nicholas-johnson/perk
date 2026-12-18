# P10 · Persistent layouts and history

[Application architecture](p10-application-architecture.md) · [Guide and examples](../site/src/routes/docs/pages-and-routes.md#persistent-layouts-and-history)

## Implementation

The [reading room](../examples/navigation) retains the search field when moving between the desk and a book. Open `/preview` to reset the layout. The [desk](../examples/navigation/src/routes/(desk)/index.perk) demonstrates a per-entry bookmark snapshot, a shared bookmark cache and shallow view changes.

- The compiler links [history support](../crates/perk-compiler/src/navigation-history.js) only for navigation-enabled pages using a persistent region or a history API. A plain link or a persistent marker by itself adds zero script.
- The [navigation module](../crates/perk-compiler/src/navigation.js) always obtains fresh destination HTML for changes between routes. Regions marked with `data-perk-persist` survive only if the next identity, key and server-rendered shell match. A single `data-perk-outlet` may receive new content. The page's effects and event subscriptions are disposed on a full route change. [P21](p21-persistent-layout-lifecycle.md) adds a separate lifetime for resources owned by a persistent region.
- `pushState` and `replaceState` keep the same origin and pathname. Traversal between related entries reuses the current page without another GET. The reactive `page.state` and optional `snapshot({ capture, restore })` values are held in memory per entry. The only Perk field written into browser history is an integer index. Use stable element IDs for focus restoration.
- `layoutCache(key)` returns the Map for one mounted layout region. Supply a server-rendered `perk-identity` meta tag with a public, opaque session label on all personalised pages. Without this tag every page is anonymous. A changed identity discards the previous partition, including all region caches and snapshots. After successful server sign-out, call `clearNavigation()` and leave the signed-in page. This cancels outstanding visits and prevents old regions being transplanted. Applications must clear their own stores and handle session changes in other tabs.
- A reload starts a new session of the browser module. Shallow state is transient. Use ordinary routes for bookmarkable content. Keep snapshot values small, synchronous and structured-cloneable. Persistent regions retain browser DOM state. Store shared application state explicitly in the region cache.

## Verification

Run the [Chromium suite](../examples/navigation/tests/navigation.cjs) with `playwright-core` available to Node and `CHROME_BIN` pointing at Chromium. The test launches the Rust executable with an empty `PATH`.

```sh
cargo build --locked -p navigation-demo
node examples/navigation/tests/navigation.cjs
```

The suite compares direct visits without JavaScript to managed visits. It checks Back and Forward, restored focus and scroll, stale request cancellation, page subscription disposal, preserved input nodes, no requests on shallow traversal, identity changes and sign-out. The [budget check](../.github/scripts/browser-budget.py) measures cold production responses.

| Cold visit | JavaScript | gzip |
| --- | ---: | ---: |
| Catalogue and new arrivals | 0 B | 0 B |
| Preview, basic navigation | 7,455 B | 2,918 B |
| Book 42, persistent layout | 16,066 B | 6,872 B |
| Desk, all history controls | 20,505 B | 8,597 B |
| Chapter one, persistent narration | 20,523 B | 8,727 B |

The shared navigation module is 7,390 B, an increase of 864 B since P4. Persistent layouts and history APIs use an additional shared 2,522 B module. Pages using `onLayoutMount` load a further 445 B helper. Each is fetched once per content hash.
