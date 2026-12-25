import XCTest
@testable import PerkCore
private struct ReviewReply:Transport {
    func send(_ request: HTTPRequest) async throws -> HTTPResponse {
        HTTPResponse(status:200,body:Data(#"{"redirect":"/"}"#.utf8))
    }
}
@MainActor final class EditorTests: XCTestCase {
    func testScope() async throws {
        let manifest = try Manifest(json:JSON.parse(#"{"v":1,"screens":[{"path":"/","params":[],"optional":[],"document":{"v":1,"functions":{"save":{"async":true,"params":[],"result":"void","steps":[{"let":"text","value":{"path":["draft"]}},{"expr":{"bool":true},"op":"=","set":"saving"},{"args":[{"lit":"save"},{"obj":[{"key":"text","value":{"path":["text"]}}]}],"effect":"native","let":"ack"},{"expr":{"bool":false},"op":"=","set":"saving"},{"else":[],"if":{"left":{"path":["ack","status"]},"op":"===","right":{"lit":"success"}},"then":[{"expr":{"path":["text"]},"op":"=","set":"resultText"},{"expr":{"bool":false},"op":"=","set":"open"}]}]}},"state":{"open":{"bool":true},"draft":{"lit":"A"},"resultText":{"lit":"idle"},"saving":{"bool":false}},"style":[],"tree":[{"widget":"Screen","attrs":{"title":{"lit":"Editor"},"confirmLeave":{"op":"!==","left":{"path":["draft"]},"right":{"lit":""}}},"on":{},"children":[{"widget":"Text","attrs":{},"on":{},"children":[{"text":"Saved "},{"expr":{"path":["resultText"]}}]},{"widget":"Text","attrs":{},"on":{},"children":[{"expr":{"test":{"path":["saving"]},"yes":{"lit":"Busy"},"no":{"lit":"Ready"}}}]},{"widget":"Button","attrs":{},"on":{"click":{"steps":[{"set":"draft","op":"=","expr":{"lit":"B"}},{"set":"open","op":"=","expr":{"bool":true}}]}},"children":[{"text":"Open B"}]},{"widget":"Button","attrs":{"action":{"lit":"/toggle"}},"on":{},"children":[{"text":"Other action"}]},{"widget":"Sheet","attrs":{"title":{"lit":"Editor"},"open":{"path":["open"]}},"on":{"input":{"set":"open","op":"=","expr":{"path":["__perkInput"]},"param":"__perkInput","inputType":"boolean"}},"children":[{"widget":"TextField","attrs":{"label":{"lit":"Text"},"value":{"path":["draft"]}},"on":{"input":{"set":"draft","op":"=","expr":{"path":["__perkInput"]},"param":"__perkInput"}},"children":[]},{"widget":"Button","attrs":{},"on":{"click":{"args":[],"eventInput":false,"run":"save"}},"children":[{"text":"Save"}]},{"widget":"Button","attrs":{},"on":{"click":{"set":"open","op":"=","expr":{"bool":false}}},"children":[{"text":"Cancel"}]}]}]}]}}],"not_found":null}"#))
        let config = try AppConfig(server:"https://app.test",version:"1.0")
        for scenario in ["sheet","background","post","sameTurn"] {
            let model = AppModel(config:config,manifest:manifest,tokens:MemoryTokenStore(),transport:ReviewReply())
            func front() -> ScreenSession { model.stack.last! }
            func flattened(_ nodes:[ResolvedNode]) -> [ResolvedWidget] {
                var out = [ResolvedWidget]()
                for node in nodes {
                    if case .widget(let w) = node {
                        out.append(w)
                        out += flattened(w.children)
                    }
                }
                return out
            }
            func widgets() -> [ResolvedWidget] { flattened(front().resolved.tree) }
            func title(_ w: ResolvedWidget) -> String {
                w.children.compactMap { if case .text(let t) = $0 { return t }; return nil }.joined()
            }
            func snapshot() -> [String] { widgets().map(title).filter { !$0.isEmpty } }
            func tap(_ label:String) {
                let w=widgets().first { $0.widget=="Button" && title($0)==label }!
                front().send(id:w.id,event:"click")
            }
            func field() -> ResolvedWidget? { widgets().first{ $0.widget=="TextField" } }
            var completion: CheckedContinuation<JSON,Never>?
            model.nativeActions["save"] = { args in
                XCTAssertEqual(args["text"]?.string,"A")
                return await withCheckedContinuation { completion=$0 }
            }
            try await Task.sleep(for:.milliseconds(50))
            if scenario=="post" {
                _ = await model.post(action:"/toggle",fields:[],from:front())
                XCTAssertFalse(model.confirmingLeave)
                model.open("/",from:front())
                XCTAssertEqual(model.stack.count,2)
                XCTAssertFalse(model.confirmingLeave)
                try await Task.sleep(for:.milliseconds(50))
                model.pop(to:1)
                XCTAssertTrue(model.confirmingLeave)
                continue
            }
            tap("Save")
            if scenario=="sameTurn",let w=field(){ front().send(id:w.id,event:"input",value:"immediately changed") }
            try await Task.sleep(for:.milliseconds(25))
            if scenario=="sheet" { tap("Cancel");tap("Open B") }
            if scenario=="background" { model.suspendPolling();model.resume() }
            try await Task.sleep(for:.milliseconds(50))

            completion?.resume(returning:.outcome("success"))
            try await Task.sleep(for:.milliseconds(50))
            if scenario == "sheet" { XCTAssertEqual(field()?.attr("value"), "B") }
            if scenario == "background" { XCTAssertTrue(snapshot().contains("Ready")) }
        }
    }
}
