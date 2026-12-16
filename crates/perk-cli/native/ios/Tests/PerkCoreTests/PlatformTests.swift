import XCTest
@testable import PerkCore

private actor HeldReply: Transport {
    var waiting: CheckedContinuation<HTTPResponse, Never>?
    func send(_ request: HTTPRequest) async throws -> HTTPResponse {
        await withCheckedContinuation { waiting = $0 }
    }
    func release(_ response: HTTPResponse) {
        waiting?.resume(returning: response)
        waiting = nil
    }
}

extension AppModelTests {
    func testStaleActionCannotRedirectNewScreen() async throws {
        let transport = HeldReply()
        let app = AppModel(config: try AppConfig(server: "https://app.test", version: "1"), manifest: try manifest(), tokens: MemoryTokenStore(), transport: transport)
        await settle()
        let root = app.stack[0]
        let post = Task { await app.post(action: "/post", fields: [], from: root) }
        while await transport.waiting == nil { await Task.yield() }
        app.open("/login", from: root)
        await transport.release(HTTPResponse(status: 200, body: Data(#"{"redirect":"/todos"}"#.utf8)))
        _ = await post.value
        XCTAssertEqual(app.stack.map(\.path), ["/", "/login"])
    }

    func testMissingOrRejectedLoginClearsContent() async throws {
        for path in ["/login", "/missing"] {
            let app = AppModel(config: try AppConfig(server: "https://app.test", version: "1", loginPath: path), manifest: try manifest(), tokens: MemoryTokenStore(), transport: FakeServer())
            await settle()
            app.open("/login", from: app.stack[0])
            let old = try XCTUnwrap(app.stack.last)
            XCTAssertTrue(app.handle(.unauthorized, from: old))
            XCTAssertEqual(app.stack.count, 1)
            XCTAssertEqual(app.stack[0].phase, .signedOut)
            XCTAssertTrue(app.stack[0].resolved.tree.isEmpty)
            XCTAssertTrue(old.resolved.tree.isEmpty)
        }
    }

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

    func testValidatedCallbackResumesRequestedDestinationOnlyOnce() async throws {
        let config = try AppConfig(json: JSON.parse(#"""
        {
          "server":"https://app.test",
          "link_hosts":["example.com"],
          "auth_callback":"https://auth.example.com/callback",
          "auth_start":"/start","auth_finish":"/finish"
        }
        """#))
        let transport = FakeServer()
        let tokens = MemoryTokenStore(token: "stale")
        transport.answer { _ in (401, "{}") }
        let app = AppModel(config: config, manifest: try manifest(), tokens: tokens, transport: transport)
        await settle()
        app.deliver("https://example.com/todos?position=3")
        await settle()
        XCTAssertEqual(app.stack.last?.path, "/login")
        transport.answer { request in
            request.method == "POST" ? (200, #"{"token":"fresh"}"#) : (200, #"{"s":{"todos":[]}}"#)
        }
        app.authenticate = { launch, callback, finish in
            let state = URLComponents(url: launch, resolvingAgainstBaseURL: false)!.queryItems!.first { $0.name == "state" }!.value!
            let url = URL(string: callback.absoluteString + "?code=example&state=" + state)
            app.deliver(url!.absoluteString)
            XCTAssertEqual(app.stack.last?.path, "/login")
            finish(url)
            finish(url)
        }
        app.open("/start", from: try XCTUnwrap(app.stack.last))
        await settle()
        XCTAssertEqual(transport.lines.filter { $0 == "POST /finish" }.count, 1)
        XCTAssertEqual(app.stack.last?.path, "/todos")
        XCTAssertEqual(app.stack.last?.query, [Field("position", "3")])
        XCTAssertEqual(tokens.token, "fresh")
        app.authenticate = nil
    }

    func testRejectUnsafePostBeforeTransport() async {
        let transport = FakeServer()
        let client = Client(server: "https://app.test", version: "1", tokens: MemoryTokenStore(token: "private"), transport: transport)
        for destination in ["https://example.org/", "//example.org", "relative", "/%2Fexample.org", "/%5cexample.org", "/post#fragment", "/%0a"] {
            if case .success = await client.post(action: destination, fields: []) { XCTFail(destination) }
        }
        XCTAssertTrue(transport.requests.isEmpty)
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
