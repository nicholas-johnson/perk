import Foundation
import Observation
import XCTest
@testable import PerkCore

@MainActor final class KeyedListTests: XCTestCase {
    private func model() throws -> Screen {
        try Screen(document: JSON.parse(#"""
{
    "v": 2, "state": {"items": {}, "sync": {}, "picked": {}, "label": {"lit":"A"}},
    "tree": [{"widget":"List","children":[
        {"each":{"path":["items"]},"item":"item","index":"i","key":{"path":["item","id"]},
         "body":[{"widget":"Button","attrs":{"label":{"path":["item","title"]},"index":{"path":["i"]}},
                  "on":{"click":{"set":"picked","op":"=","expr":{"path":["item","title"]}}},
                  "children":[{"expr":{"path":["label"]}}]}]}
    ]}]
}
"""#), params: [:])
    }

    private func slots(_ result: Resolved) throws -> [ResolvedRow] {
        try XCTUnwrap(result.lists["0"]?.listRows)
    }

    func testPointEditCost() async throws {
        let clock = ContinuousClock()
        for count in [10, 1_000, 10_000] {
            var screen = try model()
            let key = "last[%]"
            let original = (0..<count).map { i in
                Val.obj(["id": .str(i == count - 1 ? key : String(i)), "title": .str("old")])
            }
            var edited = original
            edited[count - 1] = .obj(["id": .str(key), "title": .str("new")])
            var version = ListVersion()
            screen.set("items", .list(original), version: version)
            var result = screen.mounted([])
            let rows = try slots(result)
            XCTAssertEqual(result.visitedRows, count)
            XCTAssertEqual(result.renderedRows, count)
            let untouched = rows[0], last = rows[count - 1]
            withObservationTracking { _ = untouched.node } onChange: { XCTFail("untouched row invalidated") }
            let updated = expectation(description: "edited row invalidated")
            withObservationTracking { _ = last.node } onChange: { updated.fulfill() }
            var visits = 0, renders = 0
            // Reuse two storage snapshots. Measure only delivery and rendering.
            let elapsed = clock.measure {
                for edit in 0..<100 {
                    version = version.editing(key)
                    screen.set("items", .list(edit.isMultiple(of: 2) ? edited : original), version: version)
                    result = screen.mounted([], previous: result)
                    visits += result.visitedRows
                    renders += result.renderedRows
                }
            }
            await fulfillment(of: [updated], timeout: 1)
            print("\(count) keyed rows, 100 edits, \(visits) visits, \(renders) renders, \(elapsed)")
            XCTAssertEqual(visits, 100)
            XCTAssertEqual(renders, 100)
            let final = try slots(result)
            XCTAssertTrue(final[0] === untouched && final[count - 1] === last)
        }
    }

    func testIncomingDeltaAndDeletion() async throws {
        let home = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: home) }
        let client = Client(server: "https://app.test", version: "1", tokens: MemoryTokenStore(token: "a"))
        let spec = try JSON.parse(#"{"path":"/sync","name":"items","status":"sync","query":null}"#)
        let store = try XCTUnwrap(LocalCollection(spec, client, directory: home))
        var screen = try model()
        func receive(_ data: String, _ prior: Resolved? = nil) async throws -> Resolved {
            try await store.accept(.object(["data": try JSON.parse(data)]), submitted: nil)
            store.apply(to: &screen, binding: spec)
            return screen.mounted([], previous: prior)
        }
        let initial = try await receive(#"{"owner":"red","cursor":1,"lifetime":null,"events":[],"records":[{"id":"a","title":"A"},{"id":"b","title":"B"}]}"#)
        let edited = try await receive(#"{"owner":"red","cursor":2,"lifetime":null,"delta":true,"events":[{"sequence":2,"record":{"id":"b","title":"new"}}]}"#, initial)
        XCTAssertEqual(edited.visitedRows, 1)
        XCTAssertEqual(edited.renderedRows, 1)
        let id = try slots(edited)[1].id
        XCTAssertTrue(screen.dispatch(edited, id: id, event: "click"))
        XCTAssertEqual(screen.state["picked"]?.text, "new")
        let removed = try await receive(#"{"owner":"red","cursor":3,"lifetime":null,"delta":true,"events":[{"sequence":3,"record":{"id":"b","deleted":true}}]}"#, edited)
        XCTAssertEqual(try slots(removed).count, 1)
        XCTAssertFalse(screen.dispatch(removed, id: id, event: "click"))
    }

    func testCollectionEditsAndFallback() async throws {
        let home = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: home) }
        let client = Client(server: "https://app.test", version: "1", tokens: MemoryTokenStore(token: "a"))
        let spec = try JSON.parse(#"{"path":"","query":null,"name":"items","status":"sync"}"#)
        let store = try XCTUnwrap(LocalCollection(spec, client, directory: home))
        var screen = try model()
        func put(_ id: String, _ title: String, _ revision: Double = 0) async {
            let result = await store.edit("put", [.string("items"), .object([
                "id": .string(id), "title": .string(title), "revision": .number(revision)
            ])])
            XCTAssertEqual(result["status"], .string("success"))
        }
        await put("a", "first")
        await put("b", "second")
        store.apply(to: &screen, binding: spec)
        var result = screen.mounted([])
        let original = try slots(result)
        await put("b", "changed", 2)
        store.apply(to: &screen, binding: spec)
        result = screen.mounted([], previous: result)
        XCTAssertEqual(result.visitedRows, 1)
        XCTAssertEqual(result.renderedRows, 1)
        XCTAssertTrue(try slots(result)[0] === original[0])
        guard case .widget(let button) = original[1].node else { return XCTFail() }
        XCTAssertEqual(button.attr("label"), "changed")
        XCTAssertEqual(button.attr("index"), "1")
        XCTAssertTrue(screen.dispatch(result, id: button.id, event: "click"))
        XCTAssertEqual(screen.state["picked"]?.text, "changed")
        await put("b", "again", 3)
        await put("a", "also changed", 1)
        store.apply(to: &screen, binding: spec)
        result = screen.mounted([], previous: result)
        XCTAssertEqual(result.visitedRows, 2, "missed revision")
        XCTAssertEqual(result.renderedRows, 2)
        await put("b", "last", 4)
        store.apply(to: &screen, binding: spec)
        screen.set("label", .str("B"))
        result = screen.mounted([], previous: result)
        XCTAssertEqual(result.renderedRows, 2, "shared dependency")
        await put("c", "third")
        store.apply(to: &screen, binding: spec)
        result = screen.mounted([], previous: result)
        XCTAssertEqual(result.visitedRows, 3)
        XCTAssertEqual(result.renderedRows, 1)
    }
}
