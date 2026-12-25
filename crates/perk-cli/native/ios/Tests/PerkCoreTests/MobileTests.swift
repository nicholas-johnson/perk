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
        try c.accept(first, submitted: nil)
        try c.accept(first, submitted: nil)
        XCTAssertEqual(state(c,"unread"), .number(1))
        let name = JSON.string("tasks")
        _ = c.edit("read", [name])
        _ = c.edit("put", [name, try JSON.parse(#"{"id":"x","done":true}"#)])
        _ = c.edit("put", [name, try JSON.parse(#"{"id":"y","title":"bread"}"#)])
        _ = c.edit("delete", [name, .string("y")])
        let restored = try open()
        XCTAssertEqual(state(restored,"pending"), .number(3))
        XCTAssertEqual(state(restored,"unread"), .number(0))
        XCTAssertEqual(restored.pending, c.pending)
        let conflict = try JSON.parse(#"{"status":"conflict","data":{"owner":"red","cursor":4,"gap":true,"lifetime":60,"events":[{"sequence":4}],"records":[{"id":"x","revision":4,"deleted":true}]}}"#)
        try restored.accept(conflict, submitted: restored.pending)
        XCTAssertEqual(state(restored,"gap"), .bool(true))
        XCTAssertEqual(restored.pending?["id"], .string("y"))
        XCTAssertEqual(state(restored,"conflicts")?.array?.count, 1)
        XCTAssertThrowsError(try restored.accept(first, submitted: nil))
        _ = restored.edit("resolve", [name, .string("x"), .string("new")])
        restored.apply(to: &screen)
        XCTAssertEqual(screen.state["tasks"]?.json.array?.first?["title"], .string("milk"))
        client.tokens.token = "b"
        XCTAssertEqual(try state(open(),"locked"), .bool(true))
        client.tokens.token = "a"
        restored.lock()
        XCTAssertEqual(try state(open(),"locked"), .bool(true))
        let reverified = try open()
        try reverified.accept(conflict, submitted: nil)
        XCTAssertEqual(state(reverified,"pending"), .number(3))
        let online = try JSON.parse(#"{"data":{"owner":"red","cursor":4,"lifetime":0,"events":[],"records":[]}}"#)
        try reverified.accept(online, submitted: nil)
        XCTAssertEqual(try state(open(),"locked"), .bool(true))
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
