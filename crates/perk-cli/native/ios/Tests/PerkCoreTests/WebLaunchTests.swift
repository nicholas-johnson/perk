import XCTest
@testable import PerkCore

final class WebLaunchTests: XCTestCase {
    private let endpoint = "https://example.com/launch"
    private let value = "1234567890_ABCDE"
    private let good = "__Host-perk-embed=opaque; Secure; HttpOnly; Path=/; SameSite=Strict"

    private func policy(_ attrs: [String: String]) -> WebPolicy? {
        let values = ["id": "panel", "src": "https://example.com/page", "policy": "trusted"].merging(attrs) { _, new in new }
        return WebPolicy(ResolvedWidget(widget: "WebView", id: "1", attrs: values.mapValues(JSON.string),
                                        style: [:], on: [], fields: nil, children: []))
    }

    private func launch() throws -> WebLaunch {
        try XCTUnwrap(policy(["exchange": endpoint, "grant": value])?.launch)
    }

    func testVectors() throws {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("vectors/grants.json")
        let cases = try XCTUnwrap(JSON.parse(Data(contentsOf: file)).array)
        XCTAssertFalse(cases.isEmpty)
        for test in cases {
            let attrs = try XCTUnwrap(test.object).compactMapValues(\.string)
            XCTAssertEqual(policy(attrs)?.launch != nil, test["accepted"]?.bool, test["name"]!.string!)
        }
    }

    func testGrantIsNativeOnly() throws {
        let config = WebLaunch.configuration()
        XCTAssertNil(config.httpCookieStorage)
        XCTAssertNil(config.urlCredentialStorage)
        XCTAssertNil(config.urlCache)
        XCTAssertFalse(config.httpShouldSetCookies)
        let launch = try launch()
        let request = launch.request
        XCTAssertEqual(request.httpMethod, "POST")
        XCTAssertFalse(request.httpShouldHandleCookies)
        XCTAssertEqual(request.url?.absoluteString, endpoint)
        XCTAssertEqual(request.httpBody, Data("grant=1234567890_ABCDE".utf8))
        XCTAssertNil(request.value(forHTTPHeaderField: "Authorization"))
        XCTAssertNil(request.value(forHTTPHeaderField: "Cookie"))
        XCTAssertFalse(String(describing: launch).contains(value))
        XCTAssertNil(policy(["grant": value]))
        XCTAssertNil(policy(["exchange": endpoint]))
        XCTAssertNotEqual(policy(["exchange": endpoint, "grant": value]),
                          policy(["exchange": endpoint, "grant": value + "x"]))
        XCTAssertNotNil(policy([:]))
        XCTAssertNil(policy(["exchange": endpoint, "grant": value, "src": "https://example.com/page?g=" + value]))
        let bridge = try XCTUnwrap(policy(["exchange": endpoint, "grant": value, "send": "title:string"]))
        let message = ResolvedWidget(widget: "WebView", id: "1", attrs: ["value-title": .string("text " + value)],
                                     style: [:], on: [], fields: nil, children: [])
        XCTAssertNil(bridge.packet("title", instance: "instance", widget: message))
    }

    func testOnlyIsolatedSessionCookieAccepted() throws {
        let launch = try launch()
        func response(_ header: String, _ status: Int = 200, _ url: String? = nil) -> HTTPURLResponse {
            HTTPURLResponse(url: URL(string: url ?? endpoint)!, statusCode: status, httpVersion: nil, headerFields: ["Set-Cookie": header])!
        }
        XCTAssertEqual(launch.cookie(from: response(good))?.value, "opaque")
        XCTAssertNotNil(launch.cookie(from: response(good.replacingOccurrences(of: "Strict", with: "Lax") + "; Max-Age=60", 204)))
        XCTAssertNil(launch.cookie(from: response(good, 302)))
        XCTAssertNil(launch.cookie(from: response(good, 403)))
        XCTAssertNil(launch.cookie(from: response(good, 200, "https://example.com/other")))
        for attribute in ["; Secure", "; HttpOnly", "; Path=/", "; SameSite=Strict", "opaque", "__Host-"] {
            XCTAssertNil(launch.cookie(from: response(good.replacingOccurrences(of: attribute, with: ""))), attribute)
        }
        for extra in ["; Domain=example.com", "; Path=/", "; Secure", "; Max-Age=0", "; Max-Age=-1",
                      "; Expires=Thu, 01 Jan 1970 00:00:00 GMT", "; Expires=invalid", ", another=one"] {
            XCTAssertNil(launch.cookie(from: response(good + extra)), extra)
        }
    }
}
