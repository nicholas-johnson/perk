#!/usr/bin/env bash
# Runs on a disposable GitHub-hosted runner. Local setup is in examples/tests.
set -euo pipefail

platform=${1:?expected web, android or ios}
if [[ "$platform" == web ]]; then
    exec node examples/tests/run.cjs --platform web
fi

# Use the same Maestro distribution on macOS and Linux.
tools=$(mktemp -d "$RUNNER_TEMP/perk-mobile.XXXXXX")
curl -fsSL --retry 3 https://github.com/mobile-dev-inc/Maestro/releases/download/cli-2.14.0/maestro.zip \
    -o "$tools/maestro.zip"
echo "8ec4d45b57d8fe1cabac5063fba93fe8badd1b0768a01918be2c192b28b96500  $tools/maestro.zip" | shasum -a 256 -c -
unzip -q "$tools/maestro.zip" -d "$tools"
export MAESTRO_BIN="$tools/maestro/bin/maestro"
chmod +x "$MAESTRO_BIN"

case "$platform" in
    android)
        export PATH="$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$PATH"
        # Keep avdmanager and emulator on the same SDK preferences directory.
        export ANDROID_USER_HOME="$tools/.android"
        export ANDROID_AVD_HOME="$ANDROID_USER_HOME/avd"
        mkdir -p "$ANDROID_AVD_HOME"
        # Grant the runner user access to hardware acceleration for this VM.
        sudo chown "$(id -u)" /dev/kvm
        image="system-images;android-36;google_apis;x86_64"
        sdkmanager "platforms;android-36" "build-tools;36.0.0" "emulator" "$image"
        echo no | avdmanager create avd -n perk -k "$image" --device pixel_6 --path "$ANDROID_AVD_HOME/perk.avd"
        emulator -list-avds | grep -Fx perk
        export ANDROID_SERIAL=emulator-5554
        mkdir -p target
        emulator -avd perk -port 5554 -accel on -no-window -no-audio -no-boot-anim \
            -no-snapshot -gpu swiftshader_indirect -cores 2 -memory 2048 >target/emulator.log 2>&1 &
        emulator_pid=$!
        trap 'adb -s "$ANDROID_SERIAL" emu kill || true' EXIT
        for ((i=0; i<150; i++)); do
            if ! kill -0 "$emulator_pid" 2>/dev/null; then
                tail -50 target/emulator.log
                exit 1
            fi
            if [[ $(adb -s "$ANDROID_SERIAL" shell getprop sys.boot_completed 2>/dev/null) == 1 ]]; then
                break
            fi
            sleep 2
        done
        [[ $(adb -s "$ANDROID_SERIAL" shell getprop sys.boot_completed) == 1 ]]
        adb -s "$ANDROID_SERIAL" shell wm dismiss-keyguard
        for setting in window_animation_scale transition_animation_scale animator_duration_scale; do
            adb -s "$ANDROID_SERIAL" shell settings put global "$setting" 0
        done
        node examples/tests/run.cjs --platform android
        ;;
    ios)
        # Use a fresh iPhone. Prefer the iOS 18 runtime used by the local suite.
        runtime=$(xcrun simctl list runtimes available --json | python3 -c '
import json, sys
runtimes = [r for r in json.load(sys.stdin)["runtimes"]
            if r["identifier"].startswith("com.apple.CoreSimulator.SimRuntime.iOS-")
            and r["isAvailable"] and int(r["version"].split(".")[0]) >= 18]
def preference(r):
    version = tuple(map(int, r["version"].split(".")))
    return (version[0] == 18, version)
print(max(runtimes, key=preference)["identifier"])')
        IOS_DEVICE=$(xcrun simctl create "iPhone Perk CI" com.apple.CoreSimulator.SimDeviceType.iPhone-16-Pro "$runtime")
        export IOS_DEVICE
        trap 'xcrun simctl shutdown "$IOS_DEVICE" || true; xcrun simctl delete "$IOS_DEVICE"' EXIT
        node examples/tests/run.cjs --platform ios --resume-ios-driver
        ;;
    *) echo "Unknown platform: $platform" >&2; exit 1 ;;
esac
