import XCTest
@testable import PerkUI

final class FieldTests: XCTestCase {
    func testNewTypingWinsOverAnEarlierInputInTheSameFrame() {
        let typing = FieldValues(screen: "Pa", draft: "Pac")
        let pasted = FieldValues(screen: "Pac", draft: "Pack lunch")
        XCTAssertEqual(pasted.change(from: typing), .input("Pack lunch"))
        let caughtUp = FieldValues(screen: "Pack lunch", draft: "Pack lunch")
        XCTAssertEqual(caughtUp.change(from: pasted), .none)
        let saved = FieldValues(screen: "", draft: "Pack lunch")
        XCTAssertEqual(saved.change(from: caughtUp), .replace(""))
        XCTAssertEqual(FieldValues(screen: "", draft: "").change(from: saved), .none)
    }

    func testBackspacingDuringAnInputUpdateKeepsTheDeletion() {
        let typing = FieldValues(screen: "Pa", draft: "Pac")
        let deleted = FieldValues(screen: "Pac", draft: "Pa")
        XCTAssertEqual(deleted.change(from: typing), .input("Pa"))
    }
}
