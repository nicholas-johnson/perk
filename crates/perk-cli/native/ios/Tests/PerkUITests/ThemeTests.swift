import XCTest
import SwiftUI
import PerkCore
@testable import PerkUI

final class ThemeTests: XCTestCase {
    func testTextScalePaletteAndPlatformFallback() throws {
        let definition = try JSON.parse(#"""
          {"light":{"primary":"#123"},"dark":{"primary":"#ddeeff"},
           "fonts":{"body":"serif"},"sizes":{"body":18}}
          """#)
        let light = PerkTheme(definition: definition, dark: false, scale: 1)
        let large = PerkTheme(definition: definition, dark: true, scale: 2)
        XCTAssertEqual(light.color("primary"), Color(red: 17/255, green: 34/255, blue: 51/255))
        XCTAssertEqual(large.color("primary"), Color(red: 221/255, green: 238/255, blue: 1))
        XCTAssertEqual(light.font("body"), Font.system(size: 18, design: .serif))
        XCTAssertEqual(large.font("body"), Font.system(size: 36, design: .serif))
        XCTAssertNil(large.font("caption"))
        XCTAssertNil(PerkTheme().color("primary"))
        XCTAssertNil(PerkTheme().font("body"))
    }
}
