#if os(macOS)
import Foundation
import XCTest
@testable import PerkCore

/// Exercise the compiler output installed in each signed app. Use an in-memory
/// transport so the examples never contact the release server during tests.
extension AppModelTests {
    private func desktop(_ package: String, server: FakeServer = FakeServer(), edit: (String) -> String = { $0 }) throws -> (AppModel, Manifest) {
        guard let root = ProcessInfo.processInfo.environment["PERK_MACOS_BUNDLES"] else {
            throw XCTSkip("Run .github/scripts/macos.sh to build the desktop examples first.")
        }
        let resources = URL(fileURLWithPath: root)
            .appendingPathComponent("\(package)/macos/release/\(package).app/Contents/Resources")
        func read(_ file: String) throws -> JSON {
            try JSON.parse(Data(contentsOf: resources.appendingPathComponent(file)))
        }
        let settings = try read("perk.json")
        XCTAssertEqual(settings["dev"]?.bool, false)
        let config = try AppConfig(json: settings, allowDev: false)
        let source = try String(contentsOf: resources.appendingPathComponent("screens.json"), encoding: .utf8)
        let manifest = try Manifest(json: JSON.parse(Data(edit(source).utf8)))
        return (AppModel(config: config, manifest: manifest, tokens: MemoryTokenStore(), transport: server), manifest)
    }

    func testDesktopHelloPreservesInputAcrossResizeAndServerRebuild() async throws {
        let (app, manifest) = try desktop("hello")
        await settle()
        let screen = try XCTUnwrap(app.stack.first)
        let field = try XCTUnwrap(widgets(screen.resolved.tree, named: "TextField").first)
        screen.send(id: field.id, event: "input", value: "Ada")
        for width in [480, 960] {
            screen.resize(width)
            XCTAssertEqual(screen.compact, width == 480)
            XCTAssertTrue(texts(screen.resolved.tree).joined().contains("Hello, Ada."))
        }
        app.install(manifest)
        await settle()
        XCTAssertTrue(app.stack.first === screen)
        XCTAssertTrue(texts(screen.resolved.tree).joined().contains("Hello, Ada."))
    }

    func testDesktopNavigationReopensCurrentRouteAfterScreenEdit() async throws {
        let (app, _) = try desktop("navigation-demo")
        await settle()
        let root = try XCTUnwrap(app.stack.first)
        let link = try XCTUnwrap(widgets(root.resolved.tree, named: "Button").first?.attr("href"))
        app.open(link, from: root)
        await settle()
        let book = try XCTUnwrap(app.stack.last)
        XCTAssertTrue(texts(book.resolved.tree).joined().contains("Book 42"))
        let (_, updated) = try desktop("navigation-demo") {
            $0.replacingOccurrences(of: "Reading room", with: "Library")
        }
        app.install(updated)
        await settle()
        XCTAssertEqual(app.stack.last?.path, book.path)
        XCTAssertFalse(app.stack.last === book)
        app.pop(to: 1)
        XCTAssertEqual(app.stack.last?.title, "Library")
    }

    func testDesktopTodosRetriesAndKeepsDraftOnReload() async throws {
        let server = FakeServer()
        server.answer { _ in (0, "") }
        let (app, _) = try desktop("todos", server: server)
        await settle()
        let screen = try XCTUnwrap(app.stack.first)
        guard case .failed = screen.phase else { return XCTFail("Expected offline error") }
        let body = tasks
        server.answer { _ in (200, body) }
        screen.reload(resetState: false)
        await settle()
        XCTAssertTrue(texts(screen.resolved.tree).joined().contains("Buy milk"))
        let field = try XCTUnwrap(widgets(screen.resolved.tree, named: "TextField").first)
        screen.send(id: field.id, event: "input", value: "Walk")
        screen.reload(resetState: false)
        await settle()
        XCTAssertEqual(widgets(screen.resolved.tree, named: "TextField").first?.attr("value"), "Walk")
        XCTAssertEqual(server.requests.count, 3)
    }

    func testDesktopAccountLoginAndLogout() async throws {
        let server = FakeServer()
        server.answer { request in
            switch request.url {
            case let url where url.hasSuffix("/login"): return (200, #"{"redirect":"/account","token":"demo"}"#)
            case let url where url.hasSuffix("/logout"): return (200, #"{"redirect":"/","token":null}"#)
            default:
                guard request.headers["Authorization"] == "Bearer demo" else { return (401, "{}") }
                return (200, #"{"s":{"account":{"displayName":"Alice"}}}"#)
            }
        }
        let (app, _) = try desktop("account-demo", server: server)
        await settle()
        let root = try XCTUnwrap(app.stack.first)
        app.open(try XCTUnwrap(widgets(root.resolved.tree, named: "Button").first?.attr("href")), from: root)
        await settle()
        for action in ["/login", "/logout"] {
            let screen = try XCTUnwrap(app.stack.last)
            let button = try XCTUnwrap(widgets(screen.resolved.tree, named: "Button").first { $0.attr("action") == action })
            await app.post(action: action, fields: button.fields ?? [], from: screen)
            await settle()
            if action == "/login" {
                let account = try XCTUnwrap(app.stack.last)
                XCTAssertTrue(texts(account.resolved.tree).joined().contains("Hello, Alice"))
            }
        }
        XCTAssertNil(app.client.tokens.token)
        XCTAssertEqual(app.stack.map(\.path), ["/"])
    }
}
#endif
