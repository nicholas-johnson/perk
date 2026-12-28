# Native controls

This example asks the operating system for a single location reading after a tap. It shows only the estimated horizontal accuracy. No coordinates are saved, printed or sent to the server. The permission descriptions and platform code live under [native](native).

With a local Perk CLI built from this checkout, run either command at the workspace root.

```sh
cargo run -p perk-cli -- native run ios -p native-controls
cargo run -p perk-cli -- native run android -p native-controls
```

The [screen](src/routes/index.native.perk) declares the contract once. Perk generates `PerkAccuracy` for [SwiftUI](native/ios/Accuracy.swift) and [Compose](native/android/Accuracy.kt). The implementation requests permission on demand, handles denial and cancels pending work on removal or backgrounding. The example needs no web document or third-party SDK.

## Independent editors

Open **Independent editors**. Tap **Restore original** in B and then **Save B**. B should show **Original B** and **success** while A remains empty and **idle**. Edit the last B in the list and tap **Reorder**. The draft travels with the row. Tap **Remove B** and **Reset order**. The new row starts empty. The command simply echoes the submitted demo values.

The [screen](src/routes/editors.native.perk) uses one [component](src/lib/Editor.native.perk) four times. From the repository root, inspect it and run the [offline scenario](tests/editors.json) with no device or server.

```sh
cargo run -p perk-cli -- native inspect /editors -p native-controls --json
cargo run -p perk-cli -- native replay /editors examples/native-controls/tests/editors.json -p native-controls --json
```

## Credit demo

1. Tap **Start a credit demo**, **Use A**, then **Open current profile**. This creates a demo session and selects profile A. Starting again creates a new session.
2. On the [shared screen](src/routes/shared.native.perk), edit the note, pick a rating and switch between **Paper** and **Ink**. Check contrast, focus, dark mode and large text. Both controls use generated types and a separately packaged `RatingLabel` helper.
3. Tap **Refresh balance**. The draft survives. Disconnect from the server and repeat. The balance and spend button disappear until a successful refresh.
4. Submit an empty note to see a field error, then enter text and spend one synthetic credit. The balance should refresh to zero. If the response is lost, **Check receipt** reads the original operation without debiting again.
5. Choose **Switch to B**, confirm **Use B** and reopen the profile. Check for a fresh note and one credit. Return to A and check the original balance.
6. Select a synthetic document of up to 50 MiB. Check progress, cancellation and rejection one byte over the limit. The demo discards all file bytes.

The [resolvers and commands](src/sources.rs) use one fixed operation per session and profile. The in-memory ledger resets when the process ends. A production app needs durable operation IDs and receipts, resource authorisation and a transactional balance check. This demo uses no real funds.

## Device checks

1. On a clean simulator or emulator, open the screen. No permission prompt should appear until you press **Check accuracy**. Deny access and check for **Location permission denied**.
2. Rotate the device. The result should remain visible. At tablet width the controls sit beside one another. With accessibility text or an Android font scale of 1.5 or above, they should stack and remain reachable by scrolling.
3. Allow location in the app's system settings. With a simulated location available, check for an estimate in metres. A device without a network location provider may report **Location unavailable**.
4. Start another request and immediately hide the control or background the app. A late callback must leave the previous result unchanged. Show the control again and retry.
5. Restart the application. The accuracy estimate should be gone. A persistent preference is appropriate for display settings, never for this transient reading.

## Control catalogue

**Explore controls** opens the [order screen](src/routes/catalogue.native.perk). The [web route](src/routes/catalogue.perk) uses ordinary imports named Screen, Button and Picker. Change the delivery method and check that all three selection controls agree. Edit quantity with both the slider and the stepper. Open and dismiss the summary by touch and keyboard. Verify focus returns to the opener.

**Specialised views** uses [shared components](src/lib) and a small [platform implementation](native) for location accuracy. The optional Map widget supports selectable pins on both platforms. Configure an HTTPS tile provider and attribution for your deployment. Directions open separately in a maps app. `<Chart>` draws the weekend distances. `<Canvas>` draws a progress bar from a command list. `<RichText>` shows a heading with inline emphasis.

**Media** sends a selected or captured test image to a local action that discards it. Use synthetic images. Test cancellation, permission denial and backgrounding during capture. Android requests a full-resolution image from the system camera and discards the temporary file after reading it. **Choose a preview** keeps the selection on the screen, shows it with `<Image src={draft}>`, and posts the original bytes with `$upload` when you tap **Store preview**. The playback examples use deliberately invalid hosts. Supply HTTPS URLs to your own video and audio to verify playback and pause when leaving the screen.

```sh
cargo run -p perk-cli -- native replay /media examples/native-controls/tests/media.json -p native-controls --json
```

On both platforms test the catalogue at large text sizes, with a hardware keyboard, with reduced motion and with VoiceOver or TalkBack. Check the accessible action for each gesture, rotate during selection and dismiss a sheet while editing. Reorder a list before changing a selection and confirm the intended row receives one event. Restart Reader and verify the selected settings persist.

## Offline guide

Use the development CLI and open [Offline guide](src/routes/offline.native.perk). Choose the first demo account, then download the synthetic text. Pause after the first range and restart the app. Resume and check that progress reaches 100%. With the server offline, open the preview. Reconnect, select the second account and check that no first-account preview is available. Repeat after signing out. These identities are publicly accessible examples and must never be connected to real data.

The [P15 checklist](../../roadmap/p15-native-maturity.md) also covers camera lifecycle, older clients and sandbox purchases. This sample has no store product or verification credentials.

## Responsive library

Open **Responsive library** and select a title. Type a reading list note, then rotate or resize the window. At 600 points or dp the sidebar and detail appear together. At 840 the extra hint appears. The grid should fit the detail pane and the content should stop growing at 1200. Shrink the window again and verify that the title and note remain. Back returns to the book list, then a second Back leaves the screen. With accessibility text or Android font scale at least 1.5, check for a single pane and one grid column even in landscape.

**Device sessions** demonstrates biometric prompts, a one-minute local reminder, location tracking and background audio. Use a test device, provide your own HTTPS audio URL and stop the sessions when done.
