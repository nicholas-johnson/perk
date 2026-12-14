// swift-tools-version:5.9
//
// The Perk runtime, as the app links it. `perk native` copied the sources
// beside this file, so there is nothing to fetch.

import PackageDescription

let package = Package(
    name: "Perk",
    platforms: [.iOS(.v17)],
    products: [
        .library(name: "PerkCore", targets: ["PerkCore"]),
        .library(name: "PerkUI", targets: ["PerkUI"]),
    ],
    targets: [
        .target(name: "PerkCore", path: "Sources/PerkCore"),
        .target(name: "PerkUI", dependencies: ["PerkCore"], path: "Sources/PerkUI"),
    ]
)
