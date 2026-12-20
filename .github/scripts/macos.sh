#!/bin/sh
# Run from the workspace root on macOS with the Apple developer tools.
set -eu
cargo test --locked -p perk-cli native::macos
cargo build --locked -p perk-cli
target_dir=$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
export PERK_MACOS_BUNDLES="$target_dir/perk-native"
for package in hello todos navigation-demo account-demo; do
    PERK_NATIVE_SERVER=https://example.invalid "$target_dir/debug/perk" native build macos -p "$package"
    app="$PERK_MACOS_BUNDLES/$package/macos/release/$package.app"
    plutil -lint "$app/Contents/Info.plist"
    test -x "$app/Contents/MacOS/PerkApp"
    test -s "$app/Contents/Resources/AppIcon.icns"
done
swift test --package-path crates/perk-cli/native/ios
