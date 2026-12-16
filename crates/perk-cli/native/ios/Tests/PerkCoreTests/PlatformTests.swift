import XCTest
@testable import PerkCore

extension AppModelTests {
    func testLateResponsesCannotReplaceCurrentIdentity() async {
        let tokens = MemoryTokenStore(token: "old")
        let server = FakeServer()
        let client = Client(server: "https://app.test", version: "1", tokens: tokens, transport: server)
        server.answer { _ in
            tokens.token = "fresh"
            return (401, "{}")
        }
        _ = await client.data(path: "/", query: [])
        XCTAssertEqual(tokens.token, "fresh")
        server.answer { _ in
            tokens.token = "newer"
            return (200, #"{"token":"late"}"#)
        }
        _ = await client.post(action: "/login", fields: [])
        XCTAssertEqual(tokens.token, "newer")
    }

    func testDeliveryVectors() throws {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("vectors/delivery.json")
        let cases = try XCTUnwrap(JSON.parse(Data(contentsOf: file)).array)
        XCTAssertFalse(cases.isEmpty)
        for test in cases {
            let url = test["url"]!.string!
            XCTAssertEqual(Platform(test).classify(url).rawValue, test["kind"]?.string, url)
        }
    }

    func testTabsLinksAndCallbacks() async throws {
        let config = try AppConfig(json: JSON.parse(#"""
        {
          "server":"https://example.com",
          "tabs":[{"label":"One","path":"/"},{"label":"Two","path":"/login"}],
          "link_hosts":["example.com"],
          "auth_callback":"https://auth.example.com/callback",
          "auth_start":"/start","auth_finish":"/finish","push_action":"/device"
        }
        """#))
        let transport = FakeServer()
        transport.answer { _ in (200, "{}") }
        let app = AppModel(config: config, manifest: try manifest(), tokens: MemoryTokenStore(), transport: transport)
        await settle()
        app.deliver("https://example.com/blog/test?position=3#two%20words")
        XCTAssertEqual(app.stack.last?.query, [Field("position", "3"), Field("fragment", "two words")])
        let detail = app.stack.last
        app.select(1)
        XCTAssertEqual(app.stack.map(\.path), ["/login"])
        app.deliver("https://auth.example.com/callback?code=123")
        app.deliver("https://unknown.example.com/path")
        XCTAssertEqual(app.stack.count, 1)
        app.select(0)
        XCTAssertTrue(app.stack.last === detail)
        let auth = Authentication()
        let launch = try XCTUnwrap(auth.launch(config))
        XCTAssertFalse(launch.absoluteString.contains(auth.verifier))
        let callback = "https://auth.example.com/callback?code=123&state="
        XCTAssertNil(auth.exchange(callback + "invalid", platform: config.platform))
        XCTAssertNil(auth.exchange(callback + auth.state + "&code=other", platform: config.platform))
        XCTAssertEqual(auth.exchange(callback + auth.state, platform: config.platform)?.last, Pair("verifier", auth.verifier))
        var prompts = 0
        app.requestNotifications = { prompts += 1 }
        app.open("perk:notifications", from: app.stack[0])
        XCTAssertEqual(prompts, 1)
        app.pushEvent("token", token: "test")
        await settle()
        XCTAssertTrue(transport.lines.contains("POST https://example.com/device"))
        app.client.tokens.token = "first"
        transport.answer { _ in (200, #"{"token":"second"}"#) }
        let previous = try XCTUnwrap(app.stack.last)
        await app.post(action: "/switch", fields: [], from: previous)
        XCTAssertFalse(app.stack.last === previous)
        XCTAssertTrue(app.screens(1).isEmpty)
        XCTAssertEqual(app.client.tokens.token, "second")
    }
}
