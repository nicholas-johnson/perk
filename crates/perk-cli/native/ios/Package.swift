// swift-tools-version:5.9
//
// The iOS runtime for Perk native screens.
//
// PerkCore has no UI: it reads a screen's document, evaluates it, matches
// routes and talks to the server. `swift test` runs it on a Mac against the
// vectors in `../vectors`, which the Rust reference evaluator writes.
//
// PerkUI draws what PerkCore resolves, with SwiftUI.
//
// `perk native` copies both into the app project it generates, so an app
// built with Perk has no package to fetch.

import PackageDescription

let package = Package(
    name: "Perk",
    platforms: [.iOS(.v17), .macOS(.v14)],
    products: [
        .library(name: "PerkCore", targets: ["PerkCore"]),
        .library(name: "PerkUI", targets: ["PerkUI"]),
    ],
    targets: [
        .target(name: "PerkCore", path: "Sources/PerkCore", swiftSettings: [.define("PERK_WEB")]),
        .target(name: "PerkUI", dependencies: ["PerkCore"], path: "Sources/PerkUI", swiftSettings: [.define("PERK_WEB"), .define("PERK_PHOTO"), .define("PERK_PLAYBACK"), .define("PERK_CAMERA")]),
        .testTarget(name: "PerkCoreTests", dependencies: ["PerkCore"], path: "Tests/PerkCoreTests"),
        .testTarget(name: "PerkUITests", dependencies: ["PerkUI", "PerkCore"]),
    ]
)
