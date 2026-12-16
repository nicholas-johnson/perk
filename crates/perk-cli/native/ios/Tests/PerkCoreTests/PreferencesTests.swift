import XCTest
@testable import PerkCore

final class PreferencesTests: XCTestCase {
    func testVectors() throws {
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("vectors/preferences.json")
        let cases = try XCTUnwrap(JSON.parse(Data(contentsOf: file)).array)
        XCTAssertFalse(cases.isEmpty)
        for test in cases {
            var record = PreferenceRecord(local: "", retryable: test["retryable"]!.bool!)
            for step in test["steps"]!.array! {
                switch step["op"]?.string {
                case "edit": record.edit(step["value"]!.string!, id: step["id"]!.string!)
                case "begin": _ = record.begin()
                case "ack": record.finish(step["id"]!.string!, success: true)
                case "fail": record.finish(step["id"]!.string!, success: false)
                case "restart": record.restart()
                default: XCTFail("Unknown step")
                }
                XCTAssertEqual(record.local, step["local"]?.string)
                XCTAssertEqual(record.pending, step["pending"]?.string)
                XCTAssertEqual(record.active, step["active"]?.string)
            }
        }
    }

    @MainActor
    func testRejectSessionAndNavigationResponses() async {
        let server = FakeServer()
        let client = Client(server: "https://app.test", version: "1.0", tokens: MemoryTokenStore(token: "initial"), transport: server)
        for bad in ["{}", #"{"type":"success","token":"unexpected"}"#, #"{"type":"success","redirect":"/other"}"#] {
            server.answer { _ in (200, bad) }
            let result = await client.savePreference(action: "/save", fields: [])
            XCTAssertEqual(result, .failed)
            XCTAssertEqual(client.tokens.token, "initial")
        }
    }

    @MainActor
    func testScopeSwitchCancelsQueuedSave() async throws {
        let suite = UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let server = FakeServer()
        let client = Client(server: "https://app.test", version: "1.0", tokens: MemoryTokenStore(), transport: server)
        let store = Preferences(client, defaults: defaults)
        let first = PreferenceKey(server: client.server, account: "guest", scope: "a", name: "x", action: "/save", retryable: true)
        let second = PreferenceKey(server: client.server, account: "guest", scope: "b", name: "x", action: "/save", retryable: true)
        _ = store.load(first, initial: "") { _ in }
        store.edit(first, value: "private")
        store.suspend(first)
        XCTAssertEqual(store.load(second, initial: "") { _ in }, "")
        store.flush()
        try await Task.sleep(for: .milliseconds(50))
        XCTAssertTrue(server.requests.isEmpty)
        XCTAssertEqual(store.load(first, initial: "") { _ in }, "private")
        store.suspend(first)
    }

    @MainActor
    func testPermanentFailureRequiresExplicitRetryAcrossRestart() async throws {
        let suite = UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let server = FakeServer()
        server.answer { _ in (403, "{}") }
        let client = Client(server: "https://app.test", version: "1.0", tokens: MemoryTokenStore(), transport: server)
        let key = PreferenceKey(server: client.server, account: "guest", scope: "test", name: "x", action: "/save", retryable: true)
        let first = Preferences(client, defaults: defaults)
        var status = ""
        _ = first.load(key, initial: "") { status = $0 }
        first.edit(key, value: "a")
        first.flush()
        for _ in 0..<100 where status != "failed" { try await Task.sleep(for: .milliseconds(20)) }
        XCTAssertEqual(status, "failed")
        let second = Preferences(client, defaults: defaults)
        XCTAssertEqual(second.load(key, initial: "") { status = $0 }, "a")
        second.flush()
        try await Task.sleep(for: .milliseconds(100))
        XCTAssertEqual(server.requests.count, 1)
        server.answer { _ in (200, #"{"type":"success"}"#) }
        second.retry(key)
        for _ in 0..<100 where status != "saved" { try await Task.sleep(for: .milliseconds(20)) }
        XCTAssertEqual(status, "saved")
        XCTAssertEqual(server.requests.count, 2)
        XCTAssertEqual(server.requests.first?.body, server.requests.last?.body)
    }

    @MainActor
    func testStaleCallbacksAreDropped() async throws {
        let suite = UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let server = FakeServer()
        let client = Client(server: "https://app.test", version: "1.0", tokens: MemoryTokenStore(), transport: server)
        let key = PreferenceKey(server: client.server, account: "guest", scope: "test", name: "x", action: "/save", retryable: true)
        let store = Preferences(client, defaults: defaults)
        var statuses: [String] = []
        _ = store.load(key, initial: "", status: { statuses.append($0) }, saved: { _ in XCTFail() })
        store.edit(key, value: "first")
        store.edit(key, value: "second")
        await Task.yield()
        try await Task.sleep(for: .milliseconds(20))
        XCTAssertEqual(statuses, ["queued"])
        store.edit(key, value: "third")
        store.suspend(key)
        try await Task.sleep(for: .milliseconds(20))
        XCTAssertEqual(statuses, ["queued"])
    }

    @MainActor
    func testCoalescingAndRestart() async throws {
        let suite = UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let server = FakeServer()
        server.answer { _ in (200, #"{"type":"success"}"#) }
        let client = Client(server: "https://app.test", version: "1.0", tokens: MemoryTokenStore(), transport: server)
        let key = PreferenceKey(server: client.server, account: "guest", scope: "test", name: "x", action: "/save", retryable: true)
        var first: Preferences? = Preferences(client, defaults: defaults)
        XCTAssertEqual(first?.load(key, initial: "") { _ in }, "")
        first?.edit(key, value: "one")
        first?.edit(key, value: "two")
        XCTAssertTrue(server.requests.isEmpty)
        first = nil
        let second = Preferences(client, defaults: defaults)
        var status = ""
        var saved: [String] = []
        XCTAssertEqual(second.load(key, initial: "", status: { status = $0 }, saved: { saved.append($0) }), "two")
        second.flush()
        for _ in 0..<100 where status != "saved" { try await Task.sleep(for: .milliseconds(20)) }
        XCTAssertEqual(status, "saved")
        XCTAssertEqual(server.lines, ["POST /save"])
        XCTAssertEqual(saved, ["two"])
        XCTAssertEqual(server.requests.first?.headers["perk-save"], "1")
        let body = try XCTUnwrap(server.requests.first?.body)
        XCTAssertTrue(String(decoding: body, as: UTF8.self).hasSuffix("&scope=test"))
        XCTAssertTrue(String(decoding: body, as: UTF8.self).hasPrefix("key=x&value=two&write_id="))
        client.tokens.token = "new-account"
        second.identityChanged()
        let other = PreferenceKey(server: client.server, account: PreferenceKey.account(client), scope: "test", name: "x", action: "/save", retryable: true)
        XCTAssertEqual(second.load(other, initial: "private") { _ in }, "private")
    }
}
