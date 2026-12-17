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

## Development verification

These measurements use the synthetic fixture and debug builds on 17 December 2026. The packaged reader at `8440d6f` serves 2,000 paragraphs at `/chapter/journey`. Guest responses over loopback, without compression, measured 419,561 bytes of HTML, 302,660 bytes of web JSON and 326,721 bytes of native JSON. The installed iOS shell files matched the source byte for byte. The reader file was 5,474 bytes and the editor was 2,604 bytes. The original text baseline above uses a simpler projection.

| Environment | Observed |
| --- | --- |
| iPhone 16 Pro Simulator, iOS 18.6 | The release baseline and development builds opened the catalogue. The attached WKWebView test exercised the handshake, two-way messages, a host update, guarded Back and disposal. Full navigation through an actual chapter on iPhone remains unverified. |
| Medium Phone emulator, Android 16, 2 cores, 2 GiB, software rendering | Opened a book, changed type size and reopened at the same paragraph after force-stop. Verified preview isolation visually, navigated from search to paragraph 919, switched tabs, typed through a theme change, saved and left a draft. Verified page alignment after a horizontal swipe on the long chapter. |
| Chromium | Verified scripts-disabled preview, type and position restoration, cross-context saves, escaped embedded content, missing-ID fallback, page settling, caret preservation and stale acknowledgement handling. |

During Android development the system reported a cold activity launch of 5,736 ms. A long-chapter swipe before the page-settling fix produced 22 janky frames out of 31. A later app-process sample after a long-chapter swipe measured 158,645 KiB total PSS. These are diagnostic samples under host contention. The activity launch excludes the first chapter load, and app-process PSS excludes separate renderer processes. Do not use them as release targets.

Before distribution, repeat on physical devices. Record first useful render, peak memory including renderers, scrolling responsiveness and requests per minute. Exercise VoiceOver, TalkBack, composing keyboards, offline recovery and real delivery services. The synthetic app has no configured HTTPS release server or signing identities. Neither store build was signed. The subsequent optional grant exchange is covered by protocol and transport tests and still needs a live, isolated HTTPS endpoint for device verification.
