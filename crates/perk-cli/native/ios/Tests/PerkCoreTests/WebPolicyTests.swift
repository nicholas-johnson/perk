import XCTest
@testable import PerkCore

final class WebPolicyTests: XCTestCase {
    func widget(_ attrs: [String: String]) -> ResolvedWidget {
        let defaults = ["id": "panel", "policy": "local", "asset": "index.html"]
        return ResolvedWidget(widget: "WebView", id: "1", attrs: defaults.merging(attrs) { _, new in new }.mapValues(JSON.string),
                              style: [:], on: [], fields: nil, children: [])
    }

    func testVectors() throws {
        let cases = try XCTUnwrap(loadWebCases())
        for test in cases {
            let policy = try XCTUnwrap(WebPolicy(widget(["receive": test["receive"]!.string!])))
            let event = policy.event(test["raw"]!.string!, instance: test["instance"]!.string!, ready: true)
            let accepted: Bool
            if case .message = event { accepted = true } else { accepted = false }
            XCTAssertEqual(accepted, test["accepted"]?.bool, test["name"]!.string!)
        }
    }

    func testCapabilities() throws {
        for attrs in [["asset": "../private.html"], ["asset": "/private.html"], ["receive": "back:number"],
                      ["policy": "unknown"], ["src": "https://example.org"], ["guard": "typo"]] {
            XCTAssertNil(WebPolicy(widget(attrs)))
        }
        let policy = try XCTUnwrap(WebPolicy(widget(["external": "https://example.org"])))
        XCTAssertTrue(policy.allowsExternal(URL(string: "https://example.org/abc")!))
        for link in ["file:///etc", "https://example.org:4000", "https://example.org.evil", "https://name@example.org"] {
            XCTAssertFalse(policy.allowsExternal(URL(string: link)!))
        }
    }

    func testGuardedDismissalRequiresCurrentInstance() throws {
        let w = widget(["guard": "confirm"])
        let policy = try XCTUnwrap(WebPolicy(w))
        let back = try XCTUnwrap(policy.packet("back", instance: "current", widget: w, request: "id"))
        let dismiss = back.replacingOccurrences(of: "back", with: "dismiss")
        XCTAssertEqual(policy.event(dismiss, instance: "current", ready: true), .dismiss("id"))
        XCTAssertNil(policy.event(dismiss, instance: "earlier", ready: true))
        XCTAssertNil(policy.event(dismiss, instance: "current", ready: false))
        let plain = try XCTUnwrap(WebPolicy(widget(["receive": "label:string"])))
        XCTAssertNil(plain.event(dismiss, instance: "current", ready: true))
    }

    func testLimitsAndHandshake() throws {
        let w = widget(["send": "data:string", "value-data": String(repeating: "é", count: 100000), "receive": "data:string"])
        let policy = try XCTUnwrap(WebPolicy(w))
        let ready = try XCTUnwrap(policy.packet("ready", instance: "nonce", widget: w))
        XCTAssertEqual(policy.event(ready, instance: "nonce", ready: false), .ready)
        XCTAssertNil(policy.event(ready, instance: "nonce", ready: true))
        let data = try XCTUnwrap(policy.packet("data", instance: "nonce", widget: w))
        XCTAssertNil(policy.event(data, instance: "nonce", ready: true))
        XCTAssertNil(policy.packet("undeclared", instance: "nonce", widget: w))
    }
}

extension WebPolicyTests {
    func loadWebCases() throws -> [JSON]? {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("vectors/webview.json")
        return try JSON.parse(Data(contentsOf: file)).array
    }
}
