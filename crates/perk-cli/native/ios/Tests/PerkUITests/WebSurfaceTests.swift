#if canImport(UIKit)
import XCTest
import WebKit
@testable import PerkCore
@testable import PerkUI

@available(iOS 18.4, *)
final class WebSurfaceTests: XCTestCase {
    @MainActor
    func testDocumentLifecycle() async throws {
        func widget(_ text: String) -> ResolvedWidget {
            let attrs = ["id": "panel", "policy": "local", "asset": "index.html", "guard": "confirm",
                         "send": "title:string", "receive": "seen:string", "value-title": text]
            return ResolvedWidget(widget: "WebView", id: "0", attrs: attrs.mapValues(JSON.string),
                                  style: [:], on: [], fields: nil, children: [])
        }
        let shell = """
        <!doctype html><body><textarea></textarea><script>
        window.addEventListener('message', e => {
          const p = JSON.parse(e.data)
          const reply = type => window.perk.postMessage(JSON.stringify({...p,type}))
          if (p.type === 'ready') reply('ready')
          if (p.type === 'title') reply('seen')
          if (p.type === 'back') reply('dismiss')
        })
        </script>
        """
        let host = WebHost()
        defer { host.dispose() }
        var events: [String] = []
        let first = widget("first")
        host.configure(first, policy: try XCTUnwrap(WebPolicy(first)), event: { type, value in
            events.append(type + ":" + value)
        }, open: { _ in XCTFail() }, shell: Data(shell.utf8))
        let browser = try XCTUnwrap(host.view)
        let window = UIWindow(frame: UIScreen.main.bounds)
        let controller = UIViewController()
        window.rootViewController = controller
        controller.view.addSubview(browser)
        browser.frame = controller.view.bounds
        window.makeKeyAndVisible()
        defer { window.isHidden = true }
        for _ in 0..<900 where !events.contains("seen:first") && host.problem == nil {
            try await Task.sleep(for: .milliseconds(100))
        }
        XCTAssertTrue(events.contains("seen:first"), "\(events) \(host.problem ?? "")")
        guard host.ready else { return }
        host.update(widget("</script>"))
        XCTAssertTrue(host.view === browser)
        for _ in 0..<100 where !events.contains("seen:</script>") {
            try await Task.sleep(for: .milliseconds(100))
        }
        XCTAssertTrue(events.contains("seen:</script>"))
        var left = false
        host.ask { left = true }
        XCTAssertFalse(left)
        for _ in 0..<100 where !left { try await Task.sleep(for: .milliseconds(100)) }
        XCTAssertTrue(left, "\(events), choice=\(host.choice)")
        host.active(false)
        XCTAssertEqual(events.last, "status:suspended")
        host.webViewWebContentProcessDidTerminate(browser)
        XCTAssertEqual(events.last, "status:lost")
        XCTAssertNil(host.view)
        host.webView(browser, didFinish: nil)
        XCTAssertFalse(host.ready)
    }
}
#endif
