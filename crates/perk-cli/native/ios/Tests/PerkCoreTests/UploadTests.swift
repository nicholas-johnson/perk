import XCTest
@testable import PerkCore

final class UploadTests: XCTestCase {
    func testVectors() throws {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("vectors/uploads.json")
        let cases = try XCTUnwrap(JSON.parse(Data(contentsOf: file)).array)
        XCTAssertFalse(cases.isEmpty)
        for test in cases {
            var state = UploadState()
            let limit = Int(test["maxBytes"]!.number!)
            for step in test["steps"]!.array! {
                switch step["op"]?.string {
                case "pick":
                    let bytes = Data(count: Int(step["bytes"]!.number!))
                    state.pick(Upload(name: "file", filename: "test", mime: "text/plain", data: bytes), maxBytes: limit)
                case "cancel": state.cancel()
                case "fail": state.finish(success: false)
                case "retry": state.retry()
                case "success": state.finish(success: true)
                default: XCTFail("Unknown upload operation")
                }
                XCTAssertEqual(state.status, step["status"]?.string)
                XCTAssertEqual(state.file != nil, step["retained"]?.bool)
            }
        }
    }

    func testMultipart() async throws {
        let server = FakeServer()
        server.answer { _ in (200, #"{"redirect":"/done"}"#) }
        let client = Client(server: "https://app.test", version: "1.0", tokens: MemoryTokenStore(token: "token"), transport: server)
        let file = Upload(name: "picture", filename: "a\"\r\n.txt", mime: "text/plain", data: Data("hello".utf8))
        let result = await client.post(action: "/save", fields: [Field("title", "first\nsecond")], upload: file)
        XCTAssertEqual(try result.get().redirect, "/done")
        let request = try XCTUnwrap(server.requests.first)
        XCTAssertTrue(request.headers["Content-Type"]!.hasPrefix("multipart/form-data; boundary="))
        XCTAssertEqual(request.headers["Authorization"], "Bearer token")
        let body = String(decoding: try XCTUnwrap(request.body), as: UTF8.self)
        XCTAssertTrue(body.contains("filename=\"a%22%0D%0A.txt\"\r\nContent-Type: text/plain\r\n\r\nhello\r\n"))
        XCTAssertTrue(body.contains("name=\"title\"\r\n\r\nfirst\nsecond\r\n"))
        _ = await client.post(action: "//other.test", fields: [], upload: file)
        XCTAssertEqual(server.requests.count, 1)
    }

    func testUploadCommandPostsMultipartAndReadsJSON() async throws {
        let server = FakeServer()
        server.answer { _ in (200, #"{"status":"success","data":{"bytes":5}}"#) }
        let client = Client(server: "https://app.test", version: "1.0", tokens: MemoryTokenStore(token: "token"), transport: server)
        let file = Upload(name: "image", filename: "cover.jpg", mime: "image/jpeg", data: Data("hello".utf8))
        let result = await client.uploadCommand("/store", file: file, fields: [Field("kind", "cover")])
        XCTAssertEqual(try result.get()["status"]?.string, "success")
        XCTAssertEqual(try result.get()["data"]?["bytes"]?.number, 5)
        let request = try XCTUnwrap(server.requests.first)
        XCTAssertEqual(request.headers["Perk-Client"], "native")
        XCTAssertTrue(request.headers["Content-Type"]!.hasPrefix("multipart/form-data; boundary="))
        let body = String(decoding: try XCTUnwrap(request.body), as: UTF8.self)
        XCTAssertTrue(body.contains("name=\"kind\"\r\n\r\ncover\r\n"))
        XCTAssertTrue(body.contains("name=\"image\"; filename=\"cover.jpg\""))
        _ = await client.uploadCommand("//other.test", file: file, fields: [])
        XCTAssertEqual(server.requests.count, 1)
    }
}
