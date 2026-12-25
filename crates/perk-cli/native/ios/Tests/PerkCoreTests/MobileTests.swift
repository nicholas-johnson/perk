import Foundation
import XCTest
@testable import PerkCore

@MainActor final class MobileTests: XCTestCase {
    func testOfflineQueueAndAccess() async throws {
        let home = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: home) }
        let client = Client(server: "https://app.test", version: "1", tokens: MemoryTokenStore(token: "a"))
        let spec = try JSON.parse(#"{"path":"/sync","name":"tasks","status":"sync"}"#)
        func open() throws -> LocalCollection { try XCTUnwrap(LocalCollection(spec, client, directory: home)) }
        var screen = try Screen(document: JSON.parse(#"{"v":1,"state":{"tasks":{},"sync":{}}}"#), params: [:])
        func state(_ c: LocalCollection, _ key: String) -> JSON? {
            c.apply(to: &screen)
            return screen.state["sync"]?.json[key]
        }
        let first = try JSON.parse(#"{"status":"success","data":{"owner":"red","cursor":1,"lifetime":null,"events":[{"sequence":1}],"records":[{"id":"x","title":"milk","revision":1}]}}"#)
        let c = try open()
        try await c.accept(first, submitted: nil)
        try await c.accept(first, submitted: nil)
        XCTAssertEqual(state(c,"unread"), .number(1))
        let name = JSON.string("tasks")
        let localSpec = try JSON.parse(#"{"name":"notes","path":"","id":"journal","status":"sync"}"#)
        let local = try XCTUnwrap(LocalCollection(localSpec, client, directory: home))
        _ = await local.edit("put",[.string("notes"), try JSON.parse(#"{"id":"x","title":"A"}"#)])
        let reopened = try XCTUnwrap(LocalCollection(localSpec, client, directory: home))
        let query = await reopened.edit("query",[.string("notes"),.object(["field":.string("title"),"equals":.string("A")])])
        XCTAssertEqual(query["data"]?.array?.first?["title"],.string("A"))
        XCTAssertNil(reopened.pending)
        _ = await c.edit("read", [name])
        _ = await c.edit("put", [name, try JSON.parse(#"{"id":"x","done":true}"#)])
        _ = await c.edit("put", [name, try JSON.parse(#"{"id":"y","title":"bread"}"#)])
        _ = await c.edit("delete", [name, .string("y"), .number(0)])
        let restored = try open()
        XCTAssertEqual(state(restored,"pending"), .number(3))
        XCTAssertEqual(state(restored,"unread"), .number(0))
        XCTAssertEqual(restored.pending, c.pending)
        let conflict = try JSON.parse(#"{"status":"conflict","data":{"owner":"red","cursor":4,"gap":true,"lifetime":60,"events":[{"sequence":4}],"records":[{"id":"x","revision":4,"deleted":true}]}}"#)
        try await restored.accept(conflict, submitted: restored.pending)
        XCTAssertEqual(state(restored,"gap"), .bool(true))
        XCTAssertEqual(restored.pending?["id"], .string("y"))
        XCTAssertEqual(state(restored,"conflicts")?.array?.count, 1)
        do {try await restored.accept(first, submitted:nil); XCTFail("accepted old cursor")} catch {}
        _ = await restored.edit("resolve", [name, try XCTUnwrap(state(restored,"conflicts")?.array?.first?["op"]), .string("new")])
        restored.apply(to: &screen)
        XCTAssertEqual(screen.state["tasks"]?.json.array?.first?["title"], .string("milk"))
        client.tokens.token = "b"
        XCTAssertEqual(try state(open(),"locked"), .bool(true))
        client.tokens.token = "a"
        restored.lock()
        XCTAssertEqual(try state(open(),"locked"), .bool(true))
        let reverified = try open()
        try await reverified.accept(conflict, submitted: nil)
        XCTAssertEqual(state(reverified,"pending"), .number(3))
        let testHome = home.appendingPathComponent("second")
        let other = try XCTUnwrap(LocalCollection(spec,client,directory:testHome))
        try await other.accept(first,submitted:nil)
        func update(_ rev: Int, _ status: String = "success") throws -> JSON {
            try JSON.parse(#"{"status":"\#(status)","data":{"owner":"red","cursor":\#(rev),"lifetime":null,"events":[],"records":[{"id":"x","revision":\#(rev)}]}}"#)
        }
        try await other.accept(update(2),submitted:nil)
        _ = await other.edit("put",[name,try JSON.parse(#"{"id":"x","revision":1,"title":"A"}"#)])
        XCTAssertEqual(other.pending?["base"],.number(1))
        let operation = try XCTUnwrap(other.pending)
        try await other.accept(update(2,"conflict"),submitted:operation)
        try await other.accept(update(3),submitted:nil)
        _ = await other.edit("resolve",[name,try XCTUnwrap(operation["op"]),.string("retry")])
        XCTAssertEqual(other.pending?["base"],.number(2))
        XCTAssertEqual(other.pending?["patch"],.object(["title":.string("A")]))
        let online = try JSON.parse(#"{"data":{"owner":"red","cursor":4,"lifetime":0,"events":[],"records":[]}}"#)
        try await reverified.accept(online, submitted: nil)
        XCTAssertEqual(try state(open(),"locked"), .bool(true))
    }

    func testQueuedPhotosSurviveRestart() async throws {
        let home = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: home) }
        let client = Client(server:"https://app.test",version:"1",tokens:MemoryTokenStore(token:"a"))
        let spec = try JSON.parse(#"{"path":"/sync","name":"reports","status":"sync"}"#)
        func open() throws -> LocalCollection {try XCTUnwrap(LocalCollection(spec,client,directory:home))}
        let c=try open()
        try await c.accept(JSON.parse(#"{"data":{"owner":"red","cursor":0,"lifetime":null,"events":[],"records":[]}}"#),submitted:nil)
        var files=[JSON]()
        for i in 1...3 {
            let id=await c.capture(Data([UInt8(i)]))
            files.append(.string(try XCTUnwrap(id)))
        }
        let result=await c.edit("put",[.string("reports"),.object(["id":.string("r"),"attachments":.array(files)])])
        XCTAssertEqual(result["status"],.string("success"))
        let saved=try open()
        XCTAssertEqual(saved.pending?["patch"]?["attachments"],.array(files))
        let bytes=await saved.attachment(try XCTUnwrap(files.last?.string))
        XCTAssertEqual(bytes,Data([3]))
        client.tokens.token="other"
        let blocked=await saved.attachment(try XCTUnwrap(files.last?.string))
        XCTAssertNil(blocked)
        client.tokens.token="a"
        _=await saved.edit("cancelTransfer",[.string("reports"),.string("r")])
        let paused=try open()
        XCTAssertNil(paused.pending)
        _=await paused.edit("retryTransfer",[.string("reports"),.string("r")])
        XCTAssertEqual(paused.pending,c.pending)
    }

    func testTypingAboveLargeList() async throws {
        var screen = try Screen(document: JSON.parse(#"{"v":1,"state":{"items":{},"draft":{"lit":""}},"tree":[{"widget":"List","attrs":{},"children":[{"each":{"path":["items"]},"item":"item","key":{"path":["item"]},"body":[{"widget":"Text","attrs":{},"children":[{"expr":{"path":["item"]}}]}]}]}]}"#), params: [:])
        screen.set("items", .list((1...1000).map { .str(String($0)) }))
        let first = screen.mounted([])
        guard case .widget(let list) = first.tree.first else { return XCTFail("missing list") }
        XCTAssertEqual(list.children.count, 1000)
        let clock = ContinuousClock()
        func measureReuse(_ reuse: Bool) -> Duration {
            clock.measure {
                var prior = first
                for i in 1...10 {
                    screen.set("draft", .str(String(i)))
                    prior = screen.mounted([], previous: reuse ? prior : nil, changed: ["draft"])
                    XCTAssertEqual(prior.reusedLists, reuse ? 1 : 0)
                }
            }
        }
        print("1000 rows, 10 resolutions. Full \(measureReuse(false)), reused \(measureReuse(true))")
        screen.set("items",.list((2...1001).map { .str(String($0)) }))
        XCTAssertEqual(screen.mounted([],previous:first,changed:["items"]).reusedRows,999)
        screen.set("items", .list([]))
        XCTAssertEqual(screen.mounted([], previous: first, changed: ["items"]).reusedLists, 0)
    }

    func testCapturedInputAndListReuse() async throws {
        var s = try Screen(document: JSON.parse(#"{"v":1,"state":{"draft":{"lit":"a"}},"functions":{"save":{"steps":[{"let":"input","value":{"path":["draft"]}},{"effect":"copy","args":[{"path":["input"]}]},{"if":{"left":{"path":["input"]},"op":"===","right":{"path":["draft"]}},"then":[{"set":"draft","op":"=","expr":{"lit":""}}]}]}},"tree":[{"widget":"List","children":[{"widget":"Text","children":[{"text":"row"}]}]}]}"#), params: [:])
        let view = s.mounted([])
        let bound = Bound(handler: try JSON.parse(#"{"run":"save"}"#), bindings: [])
        let program = try XCTUnwrap(ActionProgram(bound, source: s, value: nil))
        await program.run(read: { s }, write: { s.set($0,$1) }) { _, args in
            XCTAssertEqual(args.first, .string("a"))
            s.set("draft", .str("new"))
            return .outcome("success")
        }
        XCTAssertEqual(s.state["draft"]?.json, .string("new"))
        XCTAssertEqual(s.mounted([], previous:view, changed:["draft"]).reusedLists, 1)
    }
}
