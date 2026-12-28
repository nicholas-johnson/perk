import Foundation
import XCTest

@testable import PerkCore

/// Answers requests from memory, and remembers what was asked.
final class FakeServer: Transport, @unchecked Sendable {
    private let lock = NSLock()
    private var log: [HTTPRequest] = []
    private var answer: (HTTPRequest) -> (Int, String) = { _ in (404, #"{"error":"Not found."}"#) }

    var requests: [HTTPRequest] {
        lock.lock()
        defer { lock.unlock() }
        return log
    }

    /// `GET /todos/__data.json?__client=native`, without the server's name.
    var lines: [String] {
        requests.map { "\($0.method) \($0.url.replacingOccurrences(of: "https://app.test", with: ""))" }
    }

    func answer(_ with: @escaping (HTTPRequest) -> (Int, String)) {
        lock.lock()
        answer = with
        lock.unlock()
    }

    func send(_ request: HTTPRequest) async throws -> HTTPResponse {
        let answer = lock.withLock {
            log.append(request)
            return self.answer
        }
        let (status, body) = answer(request)
        if status == 0 { throw URLError(.notConnectedToInternet) }
        return HTTPResponse(status: status, body: Data(body.utf8))
    }
}

@MainActor
final class AppModelTests: XCTestCase {
    /// The screens the vectors were compiled from, as an app.
    func manifest() throws -> Manifest {
        let here = URL(fileURLWithPath: #filePath)
        let file = here.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("vectors/screens.json")
        let cases = try JSON.parse(try Data(contentsOf: file))["cases"]?.array ?? []
        func document(_ name: String) -> JSON {
            cases.first { $0["name"]?.string == name }?["document"] ?? .null
        }
        func screen(_ path: String, _ name: String, params: [String] = []) -> JSON {
            .object(["path": .string(path), "params": .array(params.map(JSON.string)), "optional": .array([]), "document": document(name)])
        }
        return try Manifest(json: .object([
            "v": .number(1),
            "screens": .array([
                screen("/", "counter"),
                screen("/todos", "todos"),
                screen("/requests", "requests"),
                screen("/editors", "editors"),
                screen("/search", "search"),
                screen("/blog/{slug}", "blog post", params: ["slug"]),
                screen("/login", "counter"),
            ]),
            "not_found": .null,
        ]))
    }

    func app(_ server: FakeServer, token: String? = nil) throws -> (AppModel, MemoryTokenStore) {
        let tokens = MemoryTokenStore(token: token)
        let config = try AppConfig(server: "https://app.test/", version: "1.2.0")
        return (AppModel(config: config, manifest: try manifest(), tokens: tokens, transport: server), tokens)
    }

    /// Lets the tasks the model started run to their end.
    func settle() async {
        for _ in 0..<50 { await Task.yield() }
        try? await Task.sleep(nanoseconds: 20_000_000)
        for _ in 0..<50 { await Task.yield() }
    }

    func widgets(_ nodes: [ResolvedNode], named name: String) -> [ResolvedWidget] {
        var out: [ResolvedWidget] = []
        for node in nodes {
            if case .widget(let w) = node {
                if w.widget == name { out.append(w) }
                out += widgets(w.children, named: name)
            }
        }
        return out
    }

    func texts(_ nodes: [ResolvedNode]) -> [String] {
        var out: [String] = []
        for node in nodes {
            switch node {
            case .text(let t): out.append(t)
            case .widget(let w): out += texts(w.children)
            case .loading(let source, _): out.append("loading \(source)")
            case .failed(_, let message, _): out.append("failed: \(message)")
            }
        }
        return out
    }

    let tasks = #"{"s":{"list":{"show":"all","showAll":true,"showOpen":false,"showDone":false,"emptyLabel":"Nothing to do.","leftLabel":"1 task left","hasDone":false,"items":[{"id":"t1","text":"Buy milk","done":false,"textClass":"open","toggleLabel":"Finish Buy milk","note":null}]}}}"#

    func testOlderBundledScreenIgnoresNewServerFields() async throws {
        let server = FakeServer()
        // The installed v1 document has no NativeView. An additive data
        // response cannot add a widget or change the installed layout.
        let body = tasks.replacingOccurrences(of: #""list":{"show""#, with: #""list":{"control":{"widget":"NativeView","name":"Dial"},"show""#)
        server.answer { _ in (200, body) }
        let (app, _) = try app(server)
        await settle()
        app.open("/todos", from: app.stack[0])
        await settle()
        let screen = app.stack[1]
        XCTAssertEqual(server.requests.first?.headers["Perk-App-Version"], "1.2.0")
        XCTAssertEqual(screen.phase, .ready)
        XCTAssertTrue(texts(screen.resolved.tree).contains("0. Buy milk"))
        XCTAssertTrue(widgets(screen.resolved.tree, named: "NativeView").isEmpty)
    }

    func testServiceIdentityAndLifecycle() async throws {
        final class Probe: ServiceBinding {
            var events = [String]()
            func refresh(_ w: ResolvedWidget, active: Bool, emit: @escaping @MainActor (String, String) -> Void) {
                events.append(active ? w.attr("value-text")! : "paused")
            }
            func close() { events.append("closed") }
            func dispatch(_ command: JSON) async -> JSON { command }
        }
        let (model, _) = try app(FakeServer())
        let owner = model.stack[0]
        let probe = Probe()
        model.makeService = { _, _, _ in probe }
        let registry = ServiceRegistry()
        func resolve(_ key: String, _ value: String, _ active: Bool = true) throws {
            let doc = try JSON.parse(Data("""
            {"v":1,"tree":[{"widget":"Service","attrs":{"name":{"lit":"Probe"},
              "identity":{"lit":"\(key)"},"value-text":{"lit":"\(value)"}}}]}
            """.utf8))
            let resolved = try Screen(document: doc, params: [:]).resolve([])
            XCTAssertTrue(resolved.tree.isEmpty)
            registry.update(resolved.services, session: owner, app: model, active: active)
        }
        try resolve("one", "A")
        try resolve("one", "A")
        try resolve("one", "B")
        try resolve("one", "B", false)
        try resolve("two", "C")
        registry.close()
        XCTAssertEqual(probe.events, ["A", "B", "paused", "closed", "C", "closed"])
    }

    func testAScreenWithNoSourcesAsksTheServerForNothing() async throws {
        let server = FakeServer()
        let (app, _) = try app(server)
        await settle()
        XCTAssertEqual(app.stack.count, 1)
        XCTAssertEqual(app.stack[0].phase, .ready)
        XCTAssertEqual(app.stack[0].title, "Hello")
        XCTAssertEqual(server.lines, [])
    }

    func testAConfigRefusesPlainHttpOutsideADebugBuild() throws {
        XCTAssertThrowsError(try AppConfig(server: "http://example.com", version: "1"))
        XCTAssertThrowsError(try AppConfig(server: "http://localhost:3000", version: "1"))
        XCTAssertThrowsError(try AppConfig(server: "http://example.com", version: "1", dev: true))
        XCTAssertThrowsError(try AppConfig(server: "example.com", version: "1"))
        XCTAssertEqual(try AppConfig(server: "http://localhost:3000/", version: "1", dev: true).server, "http://localhost:3000")
        XCTAssertEqual(try AppConfig(server: "https://example.com", version: "1").server, "https://example.com")
    }

    func testServerDataLoadsBeforeTheScreenShowsAndAnActionStartsItAgain() async throws {
        let server = FakeServer()
        server.answer { request in
            if request.method == "POST" { return (200, #"{"redirect":"/todos","token":"tok-1"}"#) }
            return (200, self.tasks)
        }
        let (app, tokens) = try app(server)
        await settle()
        app.open("/todos", from: app.stack[0])
        let todos = app.stack[1]
        XCTAssertEqual(todos.phase, .loading)
        await settle()
        XCTAssertEqual(todos.phase, .ready)
        XCTAssertEqual(server.lines, ["GET /todos/__data.json?__client=native"])
        XCTAssertTrue(texts(todos.resolved.tree).contains("0. Buy milk"))

        // Typing fills `draft`, and the Add button posts it.
        let field = widgets(todos.resolved.tree, named: "TextField")[0]
        todos.send(id: field.id, event: "input", value: "Walk the dog")
        let add = widgets(todos.resolved.tree, named: "Button")[0]
        XCTAssertEqual(add.attr("action"), "/add")
        XCTAssertFalse(add.has("disabled"))
        await app.post(action: "/add", fields: add.fields ?? [], from: todos, reset: "draft")
        await settle()

        let post = server.requests[1]
        XCTAssertEqual(post.method, "POST")
        XCTAssertEqual(post.url, "https://app.test/add")
        XCTAssertEqual(post.headers["Perk-Client"], "native")
        XCTAssertEqual(post.headers["Perk-App-Version"], "1.2.0")
        XCTAssertNil(post.headers["Authorization"])
        XCTAssertEqual(String(decoding: post.body ?? Data(), as: UTF8.self), "text=Walk+the+dog&show=all")

        // The token is kept and sent from then on. The same screen stays in
        // front, back at its initial state, with data loaded again.
        XCTAssertEqual(tokens.token, "tok-1")
        XCTAssertEqual(app.stack.count, 2)
        XCTAssertTrue(app.stack[1] === todos)
        XCTAssertEqual(server.lines.last, "GET /todos/__data.json?__client=native")
        XCTAssertEqual(server.requests.last?.headers["Authorization"], "Bearer tok-1")
        XCTAssertEqual(widgets(todos.resolved.tree, named: "TextField")[0].attr("value"), "")
        XCTAssertTrue(widgets(todos.resolved.tree, named: "Button")[0].has("disabled"))
    }

    func testProfileActionKeepsNativeResultsAndNeverReplaysALostPost() async throws {
        let server = FakeServer()
        let tokens = MemoryTokenStore(token: "alice")
        let client = Client(server: "https://app.test", version: "1", tokens: tokens, transport: server)
        let path = "/account/profile"
        server.answer { _ in (400, #"{"errors":{"name":"Required"},"values":{"name":""}}"#) }
        let invalid = await client.post(action: path, fields: [Field("name", "")])
        XCTAssertEqual(invalid, .failure(.message("Required")))
        server.answer { _ in (200, #"{"redirect":"/account","token":"alice"}"#) }
        let saved = await client.post(action: path, fields: [Field("name", "Alice L")])
        XCTAssertEqual(try saved.get().redirect, "/account")
        XCTAssertEqual(server.requests[1].headers["Perk-Client"], "native")
        XCTAssertEqual(server.requests[1].headers["Authorization"], "Bearer alice")
        server.answer { _ in (0, "") }
        let lost = await client.post(action: path, fields: [Field("name", "Another")])
        XCTAssertThrowsError(try lost.get())
        XCTAssertEqual(server.lines, Array(repeating: "POST /account/profile", count: 3))
    }

    func testA401OpensTheLoginScreenInPlaceOfTheOneThatNeededAUser() async throws {
        let server = FakeServer()
        server.answer { _ in (401, #"{"error":"Please sign in."}"#) }
        let (app, tokens) = try app(server, token: "stale")
        await settle()
        app.open("/todos", from: app.stack[0])
        await settle()
        XCTAssertEqual(app.stack.map(\.path), ["/", "/login"])
        XCTAssertNil(tokens.token, "a token the server refused is forgotten")

        // Signing in goes where the action says, and login is not left behind.
        server.answer { request in
            request.method == "POST" ? (200, #"{"redirect":"/todos","token":"fresh"}"#) : (200, self.tasks)
        }
        await app.post(action: "/login", fields: [Pair("email", "a@b.c"), Pair("skip", nil)], from: app.stack[1])
        await settle()
        XCTAssertEqual(app.stack.map(\.path), ["/", "/todos"])
        XCTAssertEqual(tokens.token, "fresh")
        XCTAssertEqual(app.stack[1].phase, .ready)
        let post = server.requests.first { $0.method == "POST" }
        XCTAssertEqual(String(decoding: post?.body ?? Data(), as: UTF8.self), "email=a%40b.c")

        // Signing out answers with no token, and the stored one is cleared.
        server.answer { request in
            request.method == "POST" ? (200, #"{"redirect":"/login","token":null}"#) : (200, self.tasks)
        }
        await app.post(action: "/logout", fields: [], from: app.stack[1])
        await settle()
        XCTAssertEqual(app.stack.map(\.path), ["/", "/login"])
        XCTAssertNil(tokens.token)
    }

    func testAnOldBuildIsToldToUpdate() async throws {
        let server = FakeServer()
        server.answer { _ in (426, #"{"error":"Update Todos to keep using it.","min_version":"2.0.0"}"#) }
        let (app, _) = try app(server)
        app.open("/todos", from: app.stack[0])
        await settle()
        XCTAssertEqual(app.updateRequired, "Update Todos to keep using it.")
    }

    func testAFailedLoadOffersRetryAndAFailedActionSaysWhy() async throws {
        let server = FakeServer()
        server.answer { _ in (0, "") }
        let (app, _) = try app(server)
        app.open("/todos", from: app.stack[0])
        let todos = app.stack[1]
        await settle()
        guard case .failed(let message) = todos.phase else { return XCTFail("\(todos.phase)") }
        XCTAssertTrue(message.contains("could not be reached"), message)

        server.answer { request in
            request.method == "POST" ? (400, #"{"errors":{"text":"Write something first."},"values":{}}"#) : (200, self.tasks)
        }
        todos.retry()
        await settle()
        XCTAssertEqual(todos.phase, .ready)
        await app.post(action: "/add", fields: [Pair("text", "")], from: todos)
        XCTAssertEqual(app.alert, "Write something first.")
        XCTAssertEqual(app.stack.count, 2)
    }

    func testAClientSourceLoadsWhenItIsReachedAndAgainWhenItsArgumentsChange() async throws {
        let server = FakeServer()
        server.answer { request in
            request.url.contains("q=rust") ? (200, #"{"s":{"results":{"total":1,"hits":[{"slug":"rust","title":"Rust"}]}}}"#) : (200, #"{"s":{"results":{"total":0,"hits":[]}}}"#)
        }
        let (app, _) = try app(server)
        app.open("/search", from: app.stack[0])
        let search = app.stack[1]
        await settle()
        XCTAssertEqual(search.phase, .ready)
        XCTAssertEqual(server.lines, [], "nothing loads until the source is on screen")

        let buttons = widgets(search.resolved.tree, named: "Button")
        search.send(id: buttons[0].id, event: "click")
        XCTAssertTrue(texts(search.resolved.tree).contains("loading results"))
        await settle()
        XCTAssertEqual(server.lines, ["GET /search/__data.json?q=&kind=post&__client=native&__only=results"])
        XCTAssertTrue(texts(search.resolved.tree).contains("0 of 0"))

        let field = widgets(search.resolved.tree, named: "TextField")[0]
        search.send(id: field.id, event: "input", value: "rust")
        XCTAssertTrue(texts(search.resolved.tree).contains("loading results"))
        await settle()
        XCTAssertEqual(server.lines.last, "GET /search/__data.json?q=rust&kind=post&__client=native&__only=results")
        XCTAssertTrue(texts(search.resolved.tree).contains("1 of 1"))

        // Going back to arguments already loaded asks for nothing.
        let count = server.requests.count
        search.send(id: field.id, event: "input", value: "")
        XCTAssertTrue(texts(search.resolved.tree).contains("0 of 0"))
        await settle()
        XCTAssertEqual(server.requests.count, count)

        // A row's link opens the screen for that path, with its parameter.
        search.send(id: field.id, event: "input", value: "rust")
        let row = widgets(search.resolved.tree, named: "Row")[0]
        server.answer { _ in (200, #"{"s":{"post":{"title":"Rust","next":"go"}}}"#) }
        app.open(row.attr("href") ?? "", from: search)
        await settle()
        XCTAssertEqual(app.stack.map(\.path), ["/", "/search", "/blog/rust"])
        XCTAssertEqual(app.stack[2].title, "rust")
        XCTAssertEqual(server.lines.last, "GET /blog/rust/__data.json?__client=native")

        // Going back loads the screen in front again and keeps its state.
        app.pop(to: 2)
        XCTAssertEqual(app.stack.count, 2)
        XCTAssertEqual(widgets(search.resolved.tree, named: "TextField")[0].attr("value"), "rust")
    }

    func testLinksLeaveTheAppWhenThereIsNoScreenForThem() async throws {
        let server = FakeServer()
        let (app, _) = try app(server)
        var opened: [String] = []
        app.openURL = { opened.append($0.absoluteString) }
        app.open("/pricing?plan=pro", from: app.stack[0])
        app.open("https://example.com/x", from: app.stack[0])
        app.open("mailto:a@b.c", from: app.stack[0])
        app.open("#top", from: app.stack[0])
        XCTAssertEqual(opened, ["https://app.test/pricing?plan=pro", "https://example.com/x", "mailto:a@b.c"])
        XCTAssertEqual(app.stack.count, 1)
    }

    func testAPathTheServerDoesNotHaveIsNotFound() async throws {
        let server = FakeServer()
        let (app, _) = try app(server)
        app.open("/blog/missing", from: app.stack[0])
        await settle()
        XCTAssertEqual(app.stack[1].phase, .notFound)
    }
}

extension AppModelTests {
    func testIndependentEditorsShareOnlyEquivalentReads() async throws {
        let server = FakeServer()
        let (app, _) = try app(server)
        server.answer { request in
            if request.method == "POST" { return (200, #"{"status":"success"}"#) }
            let id = request.url.contains("id=A") ? "A" : "B"
            return (200, #"{"s":{"original":{"paragraph":{"original_text":"Original \#(id)"}}}}"#)
        }
        app.open("/editors", from: app.stack[0])
        await settle()
        let page = try XCTUnwrap(app.stack.last)
        XCTAssertEqual(server.requests.filter { $0.url.contains("__only=original") }.count, 2)
        XCTAssertEqual(texts(page.resolved.tree).filter { $0.hasSuffix("fresh") }.count, 4)
        func buttons(_ attribute: String) -> [ResolvedWidget] {
            widgets(page.resolved.tree, named: "Button").filter { $0.attr(attribute) != nil }
        }
        let rowB = try XCTUnwrap(widgets(page.resolved.tree, named: "TextField").last)
        page.send(id: rowB.id, event: "input", value: "Edited")
        let save = try XCTUnwrap(buttons("command").last)
        await page.submit(save)
        XCTAssertEqual(texts(page.resolved.tree).filter { $0 == "success" }.count, 1)
        let payload = try JSON.parse(XCTUnwrap(server.requests.last?.body))
        XCTAssertEqual(payload["draft"]?.string, "Edited")
        XCTAssertEqual(payload["id"]?.string, "B")
        page.refresh(source: try XCTUnwrap(buttons("refresh").last?.attr("refresh")))
        XCTAssertEqual(texts(page.resolved.tree).filter { $0.contains("stale") }.count, 1)
        await settle()
        XCTAssertEqual(server.requests.filter { $0.url.contains("id=B") }.count, 2)
        XCTAssertEqual(widgets(page.resolved.tree, named: "TextField").map { $0.attr("value") }, ["", "", "", "Edited"])
    }

    func testPrivateRefreshFormAndCommands() async throws {
        let server = FakeServer()
        let (app, tokens) = try app(server, token: "same")
        func answer(id: String, name: String) {
            server.answer { request in
                if request.method == "POST" { return (200, #"{"status":"success","data":{"id":1}}"#) }
                return (200, #"{"s":{"balance":{"id":"\#(id)","name":"\#(name)","total":9},"catalogue":{"title":"Books"}}}"#)
            }
        }
        answer(id: "1", name: "Ada")
        app.selectProfile("A", from: app.stack[0])
        app.open("/requests", from: app.stack[0])
        await settle()
        let page = try XCTUnwrap(app.stack.last)
        func field() throws -> ResolvedWidget { try XCTUnwrap(widgets(page.resolved.tree, named: "TextField").first) }
        XCTAssertEqual(page.title, "fresh")
        XCTAssertEqual(try field().attr("value"), "Ada")
        XCTAssertEqual(server.requests.last?.headers["Perk-Expected-Profile"], "A")
        page.send(id: try field().id, event: "input", value: "Draft")
        answer(id: "1", name: "Changed")
        page.refresh(source: "balance")
        XCTAssertEqual(page.title, "loading")
        XCTAssertTrue(widgets(page.resolved.tree, named: "TextField").isEmpty)
        await settle()
        XCTAssertEqual(try field().attr("value"), "Draft")
        let button = try XCTUnwrap(widgets(page.resolved.tree, named: "Button").first)
        await page.submit(button)
        await settle()
        let post = try XCTUnwrap(server.requests.first { $0.method == "POST" })
        let payload = try JSON.parse(XCTUnwrap(post.body))
        XCTAssertEqual(payload["draft"]?.string, "Draft")
        XCTAssertEqual(payload["amount"]?.number, 1)
        XCTAssertEqual(server.requests.filter { $0.url.contains("__only=catalogue") }.count, 1)
        XCTAssertTrue(texts(page.resolved.tree).contains("success"))
        server.answer { _ in (503, "{}") }
        page.refresh(source: "balance")
        await settle()
        XCTAssertEqual(page.title, "failed")
        XCTAssertTrue(widgets(page.resolved.tree, named: "TextField").isEmpty)
        answer(id: "2", name: "Bea")
        page.refresh(source: "balance")
        await settle()
        XCTAssertEqual(try field().attr("value"), "Bea")
        app.selectProfile("B", from: page)
        XCTAssertTrue(page.resolved.tree.isEmpty)
        XCTAssertEqual(tokens.token, "same")
        XCTAssertEqual(app.client.profile, "B")
    }

    func testUncertainCommandNeverReplays() async throws {
        let server = FakeServer()
        let (app, _) = try app(server)
        await settle()
        for (code, body, status) in [(0, "", "unknown"), (202, "{}", "pending"), (409, "{}", "conflict"),
                                      (422, #"{"errors":{"name":"Required"}}"#, "invalid"),
                                      (200, #"{"status":"success","data":{"id":3}}"#, "success")] {
            server.answer { _ in (code, body) }
            let result = await app.stack[0].command("/save", body: .object(["operation": .string("1")]))
            XCTAssertEqual(result?["status"]?.string, status)
            if code == 422 { XCTAssertEqual(result?["errors"]?["name"]?.string, "Required") }
        }
        XCTAssertEqual(server.requests.count, 5)
    }
}

private actor DelayedReply: Transport {
    private var pending: CheckedContinuation<HTTPResponse, Never>?
    func send(_ request: HTTPRequest) async throws -> HTTPResponse {
        await withCheckedContinuation { pending = $0 }
    }
    func ready() -> Bool { pending != nil }
    func finish(_ code: Int) {
        pending?.resume(returning: HTTPResponse(status: code, body: Data(#"{"token":"other","redirect":"/login"}"#.utf8)))
    }
}

extension AppModelTests {
    func testSameTokenProfileRoundTripRejectsLateReplies() async {
        for code in [200, 401] {
            let transport = DelayedReply()
            let tokens = MemoryTokenStore(token: "same")
            let client = Client(server: "https://app.test", version: "1", tokens: tokens, transport: transport)
            client.changeProfile("A")
            let task = Task { await client.post(action: "/save", fields: []) }
            while !(await transport.ready()) { await Task.yield() }
            client.changeProfile("B")
            client.changeProfile("A")
            await transport.finish(code)
            if case .success = await task.value { XCTFail("Accepted previous profile response") }
            XCTAssertEqual(tokens.token, "same")
        }
    }
}

extension AppModelTests {
    func testRecordListValidatesEveryFieldBeforeMount() throws {
        let schema = try JSON.parse(#"[{"id":"string","enabled":"boolean"}]"#)
        XCTAssertNil(schema.invalidPath(try JSON.parse(#"[{"id":"a","enabled":true}]"#), "items"))
        let wrong = try JSON.parse(#"[{"id":"a","enabled":true},{"id":"b","enabled":"false"}]"#)
        XCTAssertEqual(schema.invalidPath(wrong, "items"), "items[1].enabled")
        XCTAssertEqual(schema.invalidPath(try JSON.parse(#"[{"id":"a"}]"#), "items"), "items[0].enabled")
        XCTAssertEqual(schema.invalidPath(try JSON.parse(#"[{"id":"a","enabled":true,"extra":1}]"#), "items"), "items[0]")
    }

    func testMultipartStagingEnforcesTheFileLimitWithoutCountingTheEnvelope() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: dir) }
        let source = dir.appendingPathComponent("document")
        try Data().write(to: source)
        let limit = 50 * 1024 * 1024
        let file = try FileHandle(forWritingTo: source)
        defer { try? file.close() }
        try file.truncate(atOffset: UInt64(limit))
        let cancelled = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return try await Client.stage(source, at: dir.appendingPathComponent("cancelled"),
                                          prefix: Data(), boundary: "b", limit: limit)
        }
        do {
            _ = try await cancelled.value
            XCTFail("Cancelled upload completed staging")
        } catch is CancellationError {}
        for extra in 0...1 {
            try file.truncate(atOffset: UInt64(limit + extra))
            let temp = dir.appendingPathComponent("upload\(extra)")
            let valid = try await Client.stage(source, at: temp, prefix: Data("head".utf8), boundary: "b", limit: limit)
            XCTAssertEqual(valid, extra == 0)
            let size = try temp.resourceValues(forKeys: [.fileSizeKey]).fileSize
            XCTAssertEqual(size, limit + 4 + (valid ? "\r\n--b--\r\n".utf8.count : 0))
        }
    }
}
