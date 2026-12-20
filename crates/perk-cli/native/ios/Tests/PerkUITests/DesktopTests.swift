#if os(macOS)
import AppKit
import XCTest
import SwiftUI
import PerkCore
@testable import PerkUI

final class DesktopTests: XCTestCase {
    func testDesktopSessionSurvivesReopeningAndClearsOnSignOut() throws {
        guard ProcessInfo.processInfo.environment["PERK_MACOS_BUNDLES"] != nil else {
            throw XCTSkip("The Mac integration suite needs an unlocked test keychain.")
        }
        let service = "dev.perk.test.\(UUID().uuidString)"
        let first = KeychainTokenStore(service: service)
        defer { first.token = nil }
        first.token = "test-session"
        let reopened = KeychainTokenStore(service: service)
        XCTAssertEqual(reopened.token, "test-session")
        reopened.token = nil
        XCTAssertNil(KeychainTokenStore(service: service).token)
    }

    @MainActor
    func testDesktopHelloKeyboardFocusAndLayoutInBothAppearances() async throws {
        guard let root = ProcessInfo.processInfo.environment["PERK_MACOS_BUNDLES"] else {
            throw XCTSkip("Run .github/scripts/macos.sh to build the desktop examples first.")
        }
        let resources = URL(fileURLWithPath: root)
            .appendingPathComponent("hello/macos/release/hello.app/Contents/Resources")
        let config = try AppConfig(json: JSON.parse(Data(contentsOf: resources.appendingPathComponent("perk.json"))))
        let manifest = try Manifest(json: JSON.parse(Data(contentsOf: resources.appendingPathComponent("screens.json"))))
        let app = AppModel(config: config, manifest: manifest, tokens: MemoryTokenStore())
        let session = try XCTUnwrap(app.stack.first)
        for _ in 0..<100 where session.phase == .loading {
            try await Task.sleep(nanoseconds: 10_000_000)
        }
        XCTAssertEqual(session.phase, .ready)
        _ = NSApplication.shared
        let host = NSHostingView(rootView: ScreenView(session: session).environment(app))
        host.sizingOptions = []
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 960, height: 680),
                              styleMask: [.titled, .resizable], backing: .buffered, defer: false)
        window.contentView = host
        window.makeKeyAndOrderFront(nil)
        defer { window.orderOut(nil) }
        func fields(_ view: NSView) -> [NSTextField] {
            if let field = view as? NSTextField { return [field] }
            return view.subviews.flatMap(fields)
        }
        for appearance in [NSAppearance.Name.aqua, .darkAqua] {
            host.appearance = NSAppearance(named: appearance)
            for width in [480, 960] {
                window.setContentSize(NSSize(width: width, height: 680))
                host.layoutSubtreeIfNeeded()
                for _ in 0..<100 where session.windowWidth != width {
                    try await Task.sleep(nanoseconds: 10_000_000)
                }
                XCTAssertEqual(session.windowWidth, width)
                let field = try XCTUnwrap(fields(host).first { $0.isEditable })
                for _ in 0..<6 {
                    if field.currentEditor() != nil { break }
                    window.selectNextKeyView(nil)
                    await Task.yield()
                }
                let editor = try XCTUnwrap(field.currentEditor())
                XCTAssertTrue(window.firstResponder === editor)
            }
        }
    }

    @MainActor
    func testDesktopExamplesLaunchIndependently() async throws {
        guard let root = ProcessInfo.processInfo.environment["PERK_MACOS_BUNDLES"] else {
            throw XCTSkip("Run .github/scripts/macos.sh to build the desktop examples first.")
        }
        for name in ["hello", "todos", "navigation-demo", "account-demo"] {
            let url = URL(fileURLWithPath: root)
                .appendingPathComponent("\(name)/macos/release/\(name).app")
            let config = NSWorkspace.OpenConfiguration()
            config.createsNewApplicationInstance = true
            config.activates = false
            let app = try await NSWorkspace.shared.openApplication(at: url, configuration: config)
            defer { app.terminate() }
            for _ in 0..<100 where !app.isFinishedLaunching && !app.isTerminated {
                try await Task.sleep(nanoseconds: 100_000_000)
            }
            XCTAssertTrue(app.isFinishedLaunching, name)
            XCTAssertFalse(app.isTerminated, name)
        }
    }
}
#endif
