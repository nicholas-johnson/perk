import Foundation
import XCTest
@testable import PerkCore

final class ControlTests: XCTestCase {
    func testSelectionPreservesCommaAndKeyedEventsAcrossReorder() throws {
        let document = try JSON.parse(Data("""
        {"v":1, "tree":[
          {"source":"items","bind":"rows","load":"server","children":[
            {"each":{"path":["rows"]},"item":"row","key":{"path":["row"]},"body":[
              {"widget":"Picker","attrs":{"label":{"path":["row"]},
                "options":{"list":[{"lit":"a,b"},{"lit":"c"}]},"value":{"path":["choice"]}},
                "on":{"input":{"param":"next","inputType":"string","set":"choice","op":"=","expr":{"path":["next"]}}}}
            ]}
          ]}
        ],"state":{"choice":{"lit":"c"}}}
        """.utf8))
        var screen = try Screen(document: document, params: [:])
        func rows(_ names: [String]) -> Resolved {
            screen.resolve([DataEntry(source: "items", args: [], loaded: .value(.list(names.map(Val.str))))])
        }
        guard case .widget(let original) = rows(["first", "second"]).tree.first else { return XCTFail("missing picker") }
        XCTAssertEqual(original.attrs["options"], .array([.string("a,b"), .string("c")]))
        let reordered = rows(["second", "first"])
        guard case .widget(let moved) = reordered.tree.last else { return XCTFail("missing moved picker") }
        XCTAssertEqual(original.id, moved.id)
        XCTAssertTrue(screen.dispatch(reordered, id: original.id, event: "input", value: "a,b"))
        XCTAssertEqual(screen.state["choice"]?.text, "a,b")
        let removed = rows(["second"])
        XCTAssertFalse(screen.dispatch(removed, id: original.id, event: "input", value: "c"))
        XCTAssertEqual(screen.state["choice"]?.text, "a,b")
    }
}
