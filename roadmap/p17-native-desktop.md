# P17 · Native desktop apps

[Roadmap](README.md) · After [P16](p16-responsive-layouts.md) · 17a and 17b released in Perk 0.11 · 17c and 17d released in Perk 0.12 and verified on macOS 15 · 17e implemented, manual VoiceOver checks pending

Build native desktop applications from existing `.native.perk` screens. Start with macOS and SwiftUI, then extend the same screen format to Windows. Desktop applications share Rust data sources, actions, authentication and configuration with the existing mobile clients.

## Delivery phases

| Phase | Work | First proof |
| --- | --- | --- |
| 17a · macOS foundation | Add macOS project generation, toolchain detection and application packaging. | `perk native run macos -p hello` opens a native window. |
| 17b · Shared Apple runtime | Share the Swift evaluator, navigation, networking and SwiftUI controls across iOS and macOS. | The existing Hello and Todos screens run unchanged. |
| 17c · Desktop interaction | Support resizable windows, menus, keyboard shortcuts, focus, adaptive layouts and accessibility. | Complete the Todos workflow using only a keyboard. |
| 17d · Development and delivery | Support live screen updates, release builds, application icons and local signing. | Open a generated `.app` from Finder without the CLI. |
| 17e · Compatibility and documentation | Add macOS CI, runtime tests, examples and desktop documentation. | Build and exercise representative applications without mobile regressions. |

## Developer experience

Perk 0.11 supports `perk native doctor` and `perk native run macos`. The Hello example opens a native SwiftUI window with a working greeting and counter. Perk 0.12 adds `perk native build macos`.

Run `cargo run -p perk-cli -- native run macos -p todos` from the repository root. The unchanged Todos screen uses the shared Swift runtime and the Rust server on port 3011. Perk 0.12 keeps Mac debug sessions in memory because ad hoc rebuilds can trigger a Keychain prompt for an earlier executable.

### Keyboard acceptance check

1. Start with an empty list. Tab to New task, type a name, then press ⌘R. The draft should remain.
2. Tab to Add and press Return. Check that the field clears, Add becomes disabled and the count reads “1 left”.
3. Tab to the checkbox and press Space. Check for “All done”. Tab to Delete, then Shift-Tab back to the checkbox and press Space to reopen the task.
4. Complete the task again, Tab to Delete and press Return. The empty state should return.
5. Add two tasks, complete one and use Tab or Shift-Tab to reach Clear completed. Press Return and verify only the open task remains.

This sequence passed using only keystrokes. In `navigation-demo`, Tab and Return opened Book 42 and ⌘[ returned to Reading room with Book 42 focused. VoiceOver and large-list performance still need separate checks.

### Commands

```sh
perk native doctor
perk native run macos
perk native build macos
```

Generate application bundles under `target/perk-native/<package>/macos/`. Reuse `[native]` settings in `perk.toml`. Development builds connect to `perk dev`, and release builds connect to the configured HTTPS server.

Target macOS 14 and later. Use SwiftUI and AppKit for platform integration. Keep desktop screens compatible with the existing native compiler and reference evaluator.

### Finder acceptance check

Build Hello with `PERK_NATIVE_SERVER=https://hello.example.invalid cargo run -p perk-cli -- native build macos -p hello`. Its screen uses local state, so the placeholder origin needs no service. Apps with Rust sources or actions need their own deployed HTTPS server.

Quit the debug app and stop `perk dev`. In Finder, open `target/perk-native/hello/macos/release/hello.app`, change the greeting and increment the counter. This passed on Apple silicon with macOS 15. The app passed strict signature verification and its icon contained ten standard and Retina representations. Set `[native] icon` to a 1024 × 1024 PNG to replace the default Perk logo.

## Compatibility and documentation (17e)

Run `sh .github/scripts/macos.sh` on a Mac with a desktop session and an unlocked Keychain. The macOS CI job runs the same script. It builds and signs Hello, Todos, Navigation and Account Demo, checks the bundles and launches each in a fresh process. The shared Swift suite reads the packaged screens and uses simulated responses for retry, login and logout. A separate test uses a unique Keychain service and removes its test session. The iOS simulator and Android build jobs remain separate.

See [macOS apps](../site/src/routes/docs/macos.md) for the example commands and supported controls. Check VoiceOver, focus and appearance manually. The layout test hosts Hello at 480 and 960 points in Aqua and Dark Aqua. It checks the width received by the screen. Visual contrast and spoken announcements still need human review.

## Acceptance checks

- Run Hello, Todos, Navigation and Account Demo on macOS using their existing native screens.
- Verify live updates, navigation, authentication, persistent credentials and server failure recovery.
- Test window resizing, keyboard navigation, VoiceOver, light and dark appearance.
- Build an ad hoc signed `.app` and launch it independently from Finder.
- Report unsupported platform capabilities during generation.
- Run shared Swift runtime tests and macOS application builds in CI. Preserve iOS and Android compatibility.

## Follow-up work

Windows is the next desktop target. Keep screen compilation and runtime contracts portable so a Windows renderer can consume the same application description.

Track distribution signing, notarisation, universal binaries, store submission, offline Rust hosting and specialised platform integrations separately.
