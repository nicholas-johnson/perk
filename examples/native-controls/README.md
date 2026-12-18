# Native controls

This example asks the operating system for a single location reading after a tap. It shows only the estimated horizontal accuracy. No coordinates are saved, printed or sent to the server. The permission descriptions and platform code live under [native](native).

With a local Perk CLI built from this checkout, run either command at the workspace root.

```sh
cargo run -p perk-cli -- native run ios -p native-controls
cargo run -p perk-cli -- native run android -p native-controls
```

The [screen](src/routes/index.native.perk) declares the contract once. Perk generates `PerkAccuracy` for [SwiftUI](native/ios/Accuracy.swift) and [Compose](native/android/Accuracy.kt). The implementation requests permission on demand, handles denial and cancels pending work on removal or backgrounding. The example needs no web document or third-party SDK.

## Device checks

1. On a clean simulator or emulator, open the screen. No permission prompt should appear until you press **Check accuracy**. Deny access and check for **Location permission denied**.
2. Rotate the device. The result should remain visible. At tablet width the controls sit beside one another. With accessibility text or an Android font scale of 1.5 or above, they should stack and remain reachable by scrolling.
3. Allow location in the app's system settings. With a simulated location available, check for an estimate in metres. A device without a network location provider may report **Location unavailable**.
4. Start another request and immediately hide the control or background the app. A late callback must leave the previous result unchanged. Show the control again and retry.
5. Restart the application. The accuracy estimate should be gone. A persistent preference is appropriate for display settings, never for this transient reading.

## Control catalogue

**Explore controls** opens the [order screen](src/routes/catalogue.native.perk). The [web route](src/routes/catalogue.perk) uses ordinary imports named Screen, Button and Picker. Change the delivery method and check that all three selection controls agree. Edit quantity with both the slider and the stepper. Open and dismiss the summary by touch and keyboard. Verify focus returns to the opener.

**Specialised views** uses [shared components](src/lib) and small [platform implementations](native). The map displays a pin with MapKit on iOS and opens the device’s map application on Android. The other views illustrate a two-bar chart, a progress ring and a styled text run. These are examples to adapt to an application.

**Media** sends a selected or captured test image to a local action that discards it. Use synthetic images. Test cancellation, permission denial and backgrounding during capture. Android requests a preview image from the system camera. The playback examples use deliberately invalid hosts. Supply HTTPS URLs to your own video and audio to verify playback and pause when leaving the screen.

On both platforms test the catalogue at large text sizes, with a hardware keyboard, with reduced motion and with VoiceOver or TalkBack. Check the accessible action for each gesture, rotate during selection and dismiss a sheet while editing. Reorder a list before changing a selection and confirm the intended row receives one event. Restart Reader and verify the selected settings persist.
