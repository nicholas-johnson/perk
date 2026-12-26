# Difficulties found while building the examples

## Shared assertions could pass with the wrong text

On iOS and Android, translating an expectation with both `testId` and `text` produced a Maestro check for the ID alone. A visible status label could pass while still saying “Available”. The [translator](../crates/perk-test/runner/native.cjs) now combines both properties on one element and rejects a text expectation on a hidden element. [Runner tests](../crates/perk-test/runner/steps.test.cjs) check both platforms, with and without an explicit timeout.

## Typing into a new field was slow

The native runner sent 1,000 backspaces even to an empty field. On the Android emulator this took over a minute, and tapping a long draft could place the caret in the middle and leave a suffix behind. Use [nativeErase](../crates/perk-test/README.md#running-shared-scenarios) for a known starting value. [Hello](hello/tests/shared/greeting.test.yaml) skips the initial erase and removes three characters when clearing Ada. The [Account editor](account-demo/src/routes/account.native.perk) offers Discard draft so a user can reliably start again. Existing scenarios keep the default.

## Android exposed the label and button separately

Returning [Hello](hello/tests/shared/greeting.test.yaml) to zero disabled Reset, but the text node still appeared enabled to Maestro. The [Compose button](../crates/perk-cli/native/android/ui/src/main/kotlin/dev/perk/ui/Widgets.kt) now places a simple text label on the control alongside its enabled state. Explicit accessibility labels still take precedence.

## Signing out left Android loading indefinitely

In [Lending Library](lending-library/tests/shared/borrow.test.yaml), sign out after a loan. In [Todos](todos/tests/shared/tasks.test.yaml), restart the server and add another task with the old session. Both actions can replace credentials and return to the same route. The app cleared private state, then tried to quietly reload a screen already in Loading. [Android navigation](../crates/perk-cli/native/android/core/src/main/kotlin/dev/perk/core/AppModel.kt) now follows the redirect and starts a fresh screen if necessary. The [regression test](../crates/perk-cli/native/android/core/src/test/kotlin/dev/perk/core/AppModelTest.kt) checks the old tree is empty and the new request uses only the replacement credentials, if any. Rebuild installed apps to pick up the fix.

## Renamed iPhones disappeared from device selection

An iPhone simulator named “Perk showcase” could not be selected even by UDID. The [iOS launcher and its tests](../crates/perk-cli/src/native/ios.rs) now use the device type when available and fall back to the name on older listings.

## One device cannot demonstrate a competing edit

The Perk Test native runner controls a single app. Its browser offline step cannot disconnect a phone. The [paired tests](tests/paired.cjs) coordinate Playwright and Maestro against one Rust process. A local proxy closes existing connections as well as blocking new requests so a long poll cannot deliver an edit during the outage. This tests server unreachability. Radio changes and physical hardware remain separate checks.

## A restart became an invalid Maestro command

The first [Checklist pairing](tests/paired.cjs) reused the launch command object for each restart. The YAML writer made the later commands references to the first one. Maestro reported `Invalid Command: a1` before opening the app. The flow writer now emits each command in full. [Coordinator tests](tests/paired.test.cjs) cover this and verify that the proxy interrupts a live request, blocks retries and reconnects.

## A competing title appeared above the visible list

After reconnecting Android in [Checklist](checklist/src/routes/index.native.perk), the list kept the edited row in view. On a compact display the conflict buttons appeared without the server title. While conflicts are pending, a notice now replaces the add form and points to the top of the list. The typed draft stays in state. The [paired test](tests/paired.cjs) scrolls to the review and checks both titles before choosing one.

## The keyboard and a task both offered Done

In [Checklist](checklist/tests/native/team.test.yaml) on Android, type a task, tap Add and leave the keyboard open. Tapping “Done” could submit the empty field again and show “Enter a title.” The task now advertises “Mark done: Milk” and “Reopen: Milk” for that example. The test checks the task by name even with the keyboard open.

## Running two simulators together strained the development machine

With Xcode, Gradle, iOS and Android active together, simulator installation stalled and Android displayed a system dialog over Hello. Run one mobile target at a time on machines with limited memory. Maestro was installed outside PATH on the development machine. Set `MAESTRO_BIN` to the executable in that case. The [suite](tests/README.md) accepts a platform and records missing tools and failed checks.

## SwiftUI replaced rapid input with an older value

In [Todos](todos/tests/shared/tasks.test.yaml) on iOS, Maestro sent “Pack lunch” and the saved task was “Pac”. The [field view](../crates/perk-cli/native/ios/Sources/PerkUI/Widgets.swift) used two independent change callbacks. One could copy a previous screen value back into a newer draft. The view now compares both values in a single update. New input wins when both change in the same frame. A change from the screen alone still resets the field. [Swift tests](../crates/perk-cli/native/ios/Tests/PerkUITests/FieldTests.swift) exercise typing, deletion, catching up and clearing after save.

## Xcode left the Maestro test driver suspended

On this Mac, Xcode sometimes installed the iOS app but left the Maestro UI test runner stopped before its first command. The XCUITest log reported a failure connecting to the simulator's device service. Resuming the suspended test driver allowed the flow to start. On a cold simulator the driver could also take over two minutes to appear. The suite now allows five minutes for driver startup unless you set `MAESTRO_DRIVER_STARTUP_TIMEOUT`. The separate UI assertion timeout is unchanged. For that specific symptom, the [suite](tests/README.md) offers an opt-in recovery flag. It watches for a newly launched Maestro driver on the selected simulator only. The [tests](tests/paired.test.cjs) distinguish stopped and running drivers, other apps and other simulators. Fix the underlying Xcode or simulator issue if it persists.

## A completed tap did not open the editor

During the second iOS [Checklist pairing](tests/paired.cjs), Maestro reported a successful tap on Edit after disconnecting. The captured screen still showed the original list without a rename field. The test now checks that the field appears and allows two retries of opening the editor. It never retries saving or resolving a conflict. An initial sign-out handles a local session left by an interrupted run. The later offline launches preserve the session.

## XCTest stalled after the second offline restart

After the editor check was added, one Chromium and iPhone simulator run timed out starting Maestro. The next run opened both editors, recovered the first edit and confirmed a pending second edit. After the second offline launch, XCTest returned HTTP 500 while reading the screen (`XCTPerformOnMainRunLoop` timed out). Maestro printed the exception but did not exit, so the failed worker had to be stopped. That run could not establish whether the phone retained the second edit.

A later run on the same simulator verified the second pending title after restart, both conflict decisions and the independent edits on both screens. Startup and screen reads can still fail under heavy load. Keep these failures in the report even when a later run passes.

To reproduce on a dedicated simulator, set `IOS_DEVICE` and run `node examples/tests/run.cjs --platform ios --app checklist --only paired`. Check both fresh-server runs and keep the logs from each. The [suite guide](tests/README.md) describes the separate workaround for a suspended driver.

## The team chooser stayed open after a tap

In a repeat pairing on iOS, Maestro reported tapping Red team. The saved screen hierarchy still showed both team buttons when the check for Connected failed. The [flow](tests/paired.cjs) now waits for the chooser to close and permits two further taps if it stays open. Once it closes, the flow still has to verify Connected and the task created in Chromium. This retry cannot repeat an offline edit or choose a conflict resolution.

With both the chooser and editor checks in place, the Chromium pairing passed twice on the iPhone simulator and twice on the Android emulator. Each run used fresh server data and verified both conflict decisions and the independent edits.

## An Account hint exceeded the browser budget

Putting a paragraph inside the conditional profile editor increased the JavaScript for `/account` from 16,700 to 16,782 bytes. The browser has to build that paragraph when Edit profile opens. The web editor now uses the existing validation message to explain the length limit. The [profile test](account-demo/tests/browser/profile.spec.ts) checks that a 61-character name shows the limit and leaves the previous name intact. The [budget check](../.github/scripts/browser-budget.py) again measures 16,700 bytes without raising the limit.

## The hosted Android emulator could not find its device

On the first Linux runner, `avdmanager` finished creating the device, but the emulator exited with `Unknown AVD name [perk]`. The [CI setup](../.github/scripts/examples.sh) now points both tools at the same temporary Android preferences and device directories. It checks the device list before launch and waits for Android to finish booting before testing. Check `emulator.log` in the diagnostic archive if the emulator exits early.

## The iOS keyboard covered Checklist sign-out

In the [0.20 release check](https://github.com/nicholas-johnson/perk/actions/runs/51942775592/attempts/1), the standalone iOS test added Milk, marked it done and waited for zero pending edits. Maestro reported tapping Sign out on this device. The failure screenshot showed the keyboard covering the bottom half of the button and “The” in the new task field. Both browser pairings had already dismissed the keyboard by restarting the app and passed their sign-out checks.

[Checklist](checklist/src/routes/index.native.perk) now places Sign out beside the sync status, above the task editor. Its accessible name remains “Sign out on this device”. The [standalone test](checklist/tests/native/team.test.yaml) still signs out with the editor active and requires the team chooser to return.
