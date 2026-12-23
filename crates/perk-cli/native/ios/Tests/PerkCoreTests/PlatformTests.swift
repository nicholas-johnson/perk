import Network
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

extension AppModelTests {
    func testOptInInstallationIsPrivateAndScopedToServer() async throws {
        let files = FileManager.default
        let root = files.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? files.removeItem(at: root) }
        func config(_ host: String, _ enabled: JSON?) throws -> AppConfig {
            var settings: [String: JSON] = ["server": .string(host)]
            settings["installation_id"] = enabled
            return try AppConfig(json: .object(settings), installationRoot: root)
        }

        let server = FakeServer()
        server.answer { _ in (200, #"{"type":"success"}"#) }
        for setting: JSON? in [nil, .bool(false), .string("true")] {
            let settings = try config("https://app.test", setting)
            XCTAssertNil(settings.installation)
            let app = AppModel(config: settings, manifest: try manifest(), tokens: MemoryTokenStore(), transport: server)
            _ = await app.client.data(path: "/", query: [])
            XCTAssertNil(server.requests.last?.headers["Perk-Installation"])
        }
        XCTAssertFalse(files.fileExists(atPath: root.path))

        let enabled = try config("https://app.test/", .bool(true))
        let id = try XCTUnwrap(enabled.installation)
        XCTAssertEqual(id.uuid.6 >> 4, 4)
        XCTAssertEqual(id.uuid.8 >> 6, 2)
        XCTAssertEqual(try config("https://app.test", .bool(true)).installation, id)
        XCTAssertNotEqual(try config("https://another.test", .bool(true)).installation, id)
        XCTAssertNotEqual(try config("https://app.test:8443", .bool(true)).installation, id)
        let directory = root.appendingPathComponent("PerkInstallations")
        XCTAssertEqual(try directory.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup, true)
        let stored = try files.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil)
        XCTAssertEqual(stored.count, 3)
        for file in stored {
            XCTAssertEqual(try file.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup, true)
        }
        let app = AppModel(config: enabled, manifest: try manifest(), tokens: MemoryTokenStore(), transport: server)
        let start = server.requests.count
        _ = await app.client.data(path: "/", query: [])
        _ = await app.client.post(action: "/sign-in", fields: [])
        _ = await app.client.savePreference(action: "/save", fields: [])
        await app.client.notify(action: "/notifications", fields: [])
        let sent = server.requests.dropFirst(start)
        XCTAssertEqual(sent.count, 4)
        for request in sent {
            XCTAssertEqual(request.headers["Perk-Installation"], id.uuidString.lowercased())
            XCTAssertTrue(request.url.hasPrefix("https://app.test/"))
            XCTAssertFalse(request.url.contains(id.uuidString.lowercased()))
        }
        _ = await app.client.data(path: "@other.test", query: [])
        _ = await app.client.post(action: "//other.test", fields: [])
        XCTAssertEqual(server.requests.count, start + 4)
        try files.removeItem(at: root)
        XCTAssertNotEqual(try config("https://app.test", .bool(true)).installation, id)
    }

    func testInstallationHeaderStopsAnonymousGETRedirects() async throws {
        let options = NWParameters.tcp
        options.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .any)
        let listener = try NWListener(using: options)
        defer { listener.cancel() }
        let listening = expectation(description: "loopback server ready")
        listener.stateUpdateHandler = { state in
            if case .ready = state { listening.fulfill() }
        }
        let queue = DispatchQueue(label: "test.installation")
        listener.newConnectionHandler = { connection in
            connection.start(queue: queue)
            connection.receive(minimumIncompleteLength: 1, maximumLength: 4096) { data, _, _, _ in
                let first = data.map { String(decoding: $0, as: UTF8.self).hasPrefix("GET /first ") } ?? false
                let status = first ? "307 Temporary Redirect\r\nLocation: /second" : "200 OK"
                let reply = "HTTP/1.1 \(status)\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                connection.send(content: Data(reply.utf8), completion: .contentProcessed { _ in connection.cancel() })
            }
        }
        listener.start(queue: queue)
        await fulfillment(of: [listening], timeout: 5)
        let port = try XCTUnwrap(listener.port)
        let request = HTTPRequest(method: "GET", url: "http://127.0.0.1:\(port.rawValue)/first",
                                  headers: ["Perk-Installation": UUID().uuidString], body: nil)
        let response = try await URLSessionTransport().send(request)
        XCTAssertEqual(response.status, 307)
    }
}

extension AppModelTests {
    func testMultipleLinkHostsGuardNavigationAndPersistSite() async throws {
        let name = "test." + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }
        let transport = FakeServer()
        transport.answer { _ in (200, #"{"s":{"todos":[]}}"#) }
        func make(_ server: String = "https://app.test", _ hosts: [String] = ["a.test","b.test"]) throws -> AppModel {
            let config = try AppConfig(json: .object([
                "server": .string(server), "link_hosts": .array(hosts.map(JSON.string)),
                "tabs": .array([.object(["label": .string("Home"), "path": .string("/")]),
                                .object(["label": .string("Login"), "path": .string("/login")])])
            ]))
            return AppModel(config: config, manifest: try manifest(), tokens: MemoryTokenStore(),
                            transport: transport, hostDefaults: defaults)
        }
        let app = try make()
        XCTAssertNil(app.client.linkHost)
        app.select(1)
        let current = app.stack[0]
        app.open("perk:host/evil.test", from: current)
        XCTAssertNil(app.client.linkHost)
        var proceed: (() -> Void)?
        current.beforeLeaving = { proceed = $0 }
        app.deliver("https://a.test/todos?i=2#word")
        XCTAssertNil(app.client.linkHost)
        XCTAssertEqual(app.selected, 1)
        try XCTUnwrap(proceed)()
        await settle()
        XCTAssertEqual(app.selected, 0)
        XCTAssertTrue(app.screens(1).isEmpty)
        XCTAssertEqual(app.stack.last?.query, [Field("i", "2"), Field("fragment", "word")])
        XCTAssertEqual(transport.requests.last?.headers["Perk-Link-Host"], "a.test")
        XCTAssertTrue(transport.requests.last?.url.hasPrefix("https://app.test/") == true)
        app.open("perk:host/b.test", from: try XCTUnwrap(app.stack.last))
        XCTAssertEqual(app.stack.map(\.path), ["/"])
        XCTAssertEqual(try make().client.linkHost, "b.test")
        let home = try XCTUnwrap(app.stack.last)
        app.open("perk:visit/evil.test/todos", from: home)
        app.open("perk:visit/a.test//evil.test/todos", from: home)
        XCTAssertEqual(app.client.linkHost, "b.test")
        proceed = nil
        home.beforeLeaving = { proceed = $0 }
        app.open("perk:visit/a.test/todos", from: home)
        XCTAssertEqual(app.client.linkHost, "b.test")
        try XCTUnwrap(proceed)()
        await settle()
        XCTAssertEqual(app.stack.last?.path, "/todos")
        XCTAssertEqual(transport.requests.last?.headers["Perk-Link-Host"], "a.test")
        XCTAssertEqual(try make().client.linkHost, "b.test")
        XCTAssertNil(try make("https://other.test").client.linkHost)
        let single = try make("https://app.test", ["b.test"])
        single.deliver("https://b.test/todos")
        await settle()
        XCTAssertNil(transport.requests.last?.headers["Perk-Link-Host"])
    }
}
