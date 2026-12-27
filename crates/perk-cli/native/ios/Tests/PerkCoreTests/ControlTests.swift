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

    func testChartKeepsNumericValuesAndLabels() throws {
        let document = try JSON.parse(Data("""
        {"v":1,"state":{"series":{"list":[{"num":0},{"num":4},{"num":2}]},"days":{"list":[{"lit":"Mon"},{"lit":"Tue"},{"lit":"Wed"}]}},
         "tree":[{"widget":"Chart","attrs":{"label":{"lit":"Opens"},"values":{"path":["series"]},"labels":{"path":["days"]},"kind":{"lit":"bars"}}}]}
        """.utf8))
        let chart = try Screen(document: document, params: [:]).resolve([]).tree.first
        guard case .widget(let widget) = chart else { return XCTFail("missing chart") }
        XCTAssertEqual(widget.attrs["values"], .array([.number(0), .number(4), .number(2)]))
        XCTAssertEqual(widget.attrs["labels"], .array([.string("Mon"), .string("Tue"), .string("Wed")]))
    }
}
