# Field Notes

This fixture exercises native navigation, embedded documents and state recovery with deterministic Rust data. It needs no content service. All test accounts are public. Use synthetic data only. The in-memory server resets when the process ends.

From the workspace root, start the server and use a second terminal for the phone commands.

```sh
cargo run -p reader -- serve
cargo run -p perk-cli -- native run ios -p reader --no-dev
cargo run -p perk-cli -- native run android -p reader --no-dev
```

Open [the library](http://127.0.0.1:3040/). With JavaScript disabled, follow the book link and read the preview. The server renders the paragraphs, links and permitted preview. On a phone, the catalogue, navigation stack and controls are native. Only the chapter body and draft editor use bundled HTML. Rebuild the phone app when a shell changes.

## Checks

- Open **The salt path**. Change the type size, theme and page mode. Reopen the chapter to check paragraph restoration. **Loose leaves** omits alternate IDs so restoration falls back to the paragraph index. **A thousand islands** has 2,000 paragraphs. **Missing entry** exercises a failed load.
- Use **Search** to change a query while loading, request another page, open an entry and return. Check that switching tabs preserves the stack. An empty cursor ends pagination.
- Use **Test accounts** to select the same account on two devices. Save a position, then open that chapter on the other device. Compare with the other test account. The server deduplicates acknowledged write IDs. The example stores guest positions separately. It makes no automatic decision about merging guest and account data.
- Open **Draft** after signing in. Edit text, switch themes, interrupt connectivity and try Back. Wait for the latest revision's acknowledgement or explicitly discard. Read the saved text at [the draft page](http://127.0.0.1:3040/editor) in another signed-in browser. This is a single-author recovery test. Concurrent editing and conflict resolution belong to an application's document service.
- Try **Image check** with a multiline caption and a test image, then cancel or exceed the 1 MiB limit. The server discards uploads.
- Test real links, sign-in providers and notifications separately with [domain and delivery configuration](../../roadmap/native-delivery.md). This fixture has no external provider, production endpoint or signing identity.

## Automated verification

```sh
cargo test --locked -p reader
cargo build --locked -p reader
node examples/reader/tests/browser.cjs
```

The optional browser test uses Playwright Core with an installed Chrome. The child Rust server runs with an empty PATH. The test opens an unscripted page, checks position recovery in two browser contexts and drives both embedded documents with a simulated host. Platform tests exercise the actual native bridge.

For the original native text baseline, use the reader fixture at commit `eeb7694`. The first version used only controls present in 0.7.0. The same fixture on the release and development checkout returned 359,012 bytes of HTML, 274,621 bytes of web JSON and 249,728 bytes of native JSON for the long chapter. These are uncompressed response sizes. The later fixture includes richer content and a separate document projection.

For device measurements, record the hardware, OS, build mode and fixture revision. Measure launch to first readable paragraph, peak resident memory, missed frames during a repeatable scroll and requests over one minute. Compare identical builds on the same device. Report the two HTML files separately with `wc -c examples/reader/web/*.html`. Emulator timing under contention does not establish a physical device performance budget.
