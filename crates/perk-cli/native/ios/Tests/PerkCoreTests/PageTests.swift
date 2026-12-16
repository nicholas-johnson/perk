import XCTest
@testable import PerkCore

final class PageTests: XCTestCase {
    @MainActor
    func testPages() async throws {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("vectors/pages.json")
        let cases = try XCTUnwrap(JSON.parse(Data(contentsOf: file)).array)
        for test in cases {
            let result = ScreenSession.mergePage(Val(json: test["previous"]!), Val(json: test["page"]!))
            if test["expected"] == .null {
                XCTAssertNil(result)
                continue
            }
            let expected = test["expected"]!
            guard case .list(let items) = result?.get("items") else { return XCTFail("missing rows") }
            XCTAssertEqual(result?.get("next").text, expected["next"]?.string)
            XCTAssertEqual(items.map { Data($0.get("id").text.utf8) }, expected["items"]?.array?.map { Data($0["id"]!.string!.utf8) })
            XCTAssertEqual(items.first?.get("label").text, "first")
        }
    }
}
