import XCTest
@testable import PerkCore

private struct VerificationServer: Transport {
    let reply: String
    func send(_ request: HTTPRequest) async throws -> HTTPResponse {
        XCTAssertEqual(request.url, "https://app.test/verify")
        XCTAssertEqual(request.headers["Authorization"], "Bearer user")
        XCTAssertEqual(request.headers["Content-Type"], "application/json")
        let data = try JSONDecoder().decode([String: String].self, from: XCTUnwrap(request.body))
        XCTAssertEqual(data, ["store": "apple", "product": "upgrade", "operation": "restore", "evidence": "proof"])
        return HTTPResponse(status: 200, body: Data(reply.utf8))
    }
}

final class PurchaseTests: XCTestCase {
    func testVerificationRequiresExplicitGrantAndOriginalAccount() async throws {
        for reply in [#"{"granted":true}"#, #"{"granted":"true"}"#,
                      #"{"granted":false}"#, #"{"granted":true,"token":"x"}"#] {
            let tokens = MemoryTokenStore()
            let client = Client(server: "https://app.test", version: "1", tokens: tokens,
                                transport: VerificationServer(reply: reply))
            XCTAssertNil(client.purchaseVerifier(action: "/verify", product: "upgrade", restore: true))
            tokens.token = "user"
            XCTAssertNil(client.purchaseVerifier(action: "//other.test", product: "upgrade", restore: true))
            let verify = try XCTUnwrap(client.purchaseVerifier(action: "/verify", product: "upgrade", restore: true))
            let granted = await verify("proof")
            XCTAssertEqual(granted, reply == #"{"granted":true}"#)
            tokens.token = "other"
            let stale = await verify("proof")
            XCTAssertFalse(stale)
        }
    }
}
