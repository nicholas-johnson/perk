// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "PerkDesktop",
    platforms: [.macOS(.v14)],
    targets: [
        .target(name: "PerkCore"),
        .target(name: "PerkUI", dependencies: ["PerkCore"]),
        .executableTarget(name: "PerkApp", dependencies: ["PerkUI"])
    ]
)
