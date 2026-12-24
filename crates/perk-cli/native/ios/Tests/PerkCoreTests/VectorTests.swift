import Foundation
import XCTest

@testable import PerkCore

/// The vectors in `crates/perk-cli/native/vectors` are written by the Rust
/// reference evaluator (`crates/perk-native-spec`). This runtime must give
/// the same answer for every case in them.
final class VectorTests: XCTestCase {
    func load(_ name: String) throws -> JSON {
        let here = URL(fileURLWithPath: #filePath)
        let file = here.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("vectors").appendingPathComponent(name)
        let json = try JSON.parse(try Data(contentsOf: file))
        XCTAssertEqual(json["v"]?.number, 1, "\(name) is for another version of the document")
        return json
    }

    /// A value from a vector file. JSON cannot hold `undefined`, `NaN` or the
    /// infinities, so a vector writes those as tagged objects.
    func fromTagged(_ j: JSON) -> Val {
        switch j {
        case .object(let o):
            if o.count == 1, o["$undefined"] != nil { return .undefined }
            if o.count == 1, let tag = o["$num"] {
                switch tag.string {
                case "Infinity": return .num(.infinity)
                case "-Infinity": return .num(-.infinity)
                default: return .num(.nan)
                }
            }
            return .obj(o.mapValues(fromTagged))
        case .array(let a): return .list(a.map(fromTagged))
        default: return Val(json: j)
        }
    }

    func toTagged(_ v: Val) -> JSON {
        switch v {
        case .undefined: return .object(["$undefined": .bool(true)])
        case .null: return .null
        case .bool(let b): return .bool(b)
        case .num(let n):
            if n.isNaN { return .object(["$num": .string("NaN")]) }
            if n.isInfinite { return .object(["$num": .string(n > 0 ? "Infinity" : "-Infinity")]) }
            return .number(n)
        case .str(let s): return .string(s)
        case .list(let items): return .array(items.map(toTagged))
        case .obj(let fields): return .object(fields.mapValues(toTagged))
        }
    }

    /// Equality that tells `"é"` from `"e"` + U+0301, which Swift's `==` does not.
    func same(_ a: JSON, _ b: JSON) -> Bool {
        switch (a, b) {
        case (.null, .null): return true
        case (.bool(let x), .bool(let y)): return x == y
        case (.number(let x), .number(let y)): return x == y
        case (.string(let x), .string(let y)): return sameText(x, y)
        case (.array(let x), .array(let y)): return x.count == y.count && zip(x, y).allSatisfy { same($0, $1) }
        case (.object(let x), .object(let y)):
            return x.count == y.count && x.allSatisfy { key, value in y[key].map { same(value, $0) } ?? false }
        default: return false
        }
    }

    func scope(_ tagged: JSON?) -> Scope {
        Scope(state: (tagged?.object ?? [:]).mapValues(fromTagged), params: [:])
    }

    func pairs(_ j: JSON?) -> [Pair] {
        (j?.array ?? []).map { Pair($0.array?[0].string ?? "", $0.array?[1].string) }
    }

    func fields(_ j: JSON?) -> [Field] {
        (j?.array ?? []).map { Field($0.array?[0].string ?? "", $0.array?[1].string ?? "") }
    }

    func json(_ pairs: [Pair]) -> JSON {
        .array(pairs.map { .array([.string($0.name), $0.text.map(JSON.string) ?? .null]) })
    }

    func json(_ fields: [Field]) -> JSON {
        .array(fields.map { .array([.string($0.name), .string($0.value)]) })
    }

    func json(_ node: ResolvedNode) -> JSON {
        switch node {
        case .text(let t): return .object(["text": .string(t)])
        case .loading(let source, let id): return .object(["loading": .string(source), "id": .string(id)])
        case .failed(let source, let message, let id): return .object(["error": .string(source), "message": .string(message), "id": .string(id)])
        case .widget(let w):
            var out: [String: JSON] = [
                "widget": .string(w.widget),
                "id": .string(w.id),
                "attrs": .object(w.attrs),
                "style": .object(w.style),
                "on": .array(w.on.map(JSON.string)),
                "children": .array(w.children.map(json)),
            ]
            if let fields = w.fields { out["fields"] = json(fields) }
            return .object(out)
        }
    }

    func json(_ resolved: Resolved) -> JSON {
        .object([
            "tree": .array(resolved.tree.map(json)),
            "sources": .array(resolved.sources.map { r in
                var o: [String: JSON] = ["name": .string(r.name), "load": .string(r.load), "args": json(r.args)]
                if r.instance != r.name { o["instance"] = .string(r.instance) }
                if let s = r.status { o["status"] = .string(s) }
                if let p = r.poll { o["poll"] = .number(Double(p)) }
                if r.hideStale { o["hideStale"] = .bool(true) }
                return .object(o)
            }),
        ])
    }

    func json(_ target: Target, _ routes: [Route]) -> JSON {
        switch target {
        case .screen(let route, let path, let params, let query):
            return .object(["kind": .string("screen"), "route": .string(routes[route].path), "path": .string(path), "params": json(params), "query": json(query)])
        case .web(let url): return .object(["kind": .string("web"), "url": .string(url)])
        case .external(let url): return .object(["kind": .string("external"), "url": .string(url)])
        case .none: return .object(["kind": .string("none")])
        }
    }

    func testExpressions() throws {
        let cases = try load("expressions.json")["cases"]?.array ?? []
        XCTAssertGreaterThan(cases.count, 300)
        for c in cases {
            let source = c["source"]?.string ?? ""
            let value = Evaluate.eval(c["expr"], scope(c["scope"]))
            let label = "`\(source)` with \(String(describing: c["scope"]))"
            XCTAssertTrue(same(toTagged(value), c["value"] ?? .null), "\(label): value is \(toTagged(value)), expected \(String(describing: c["value"]))")
            XCTAssertTrue(sameText(value.text, c["text"]?.string ?? "<none>"), "\(label): text is \(value.text), expected \(String(describing: c["text"]))")
            XCTAssertEqual(value.truthy, c["truthy"]?.bool, "\(label): truthiness")
        }
    }

    func testHandlers() throws {
        let cases = try load("handlers.json")["cases"]?.array ?? []
        XCTAssertGreaterThan(cases.count, 200)
        for c in cases {
            let source = c["source"]?.string ?? ""
            let label = "`\(source)` with \(String(describing: c["state"])) and value \(String(describing: c["value"]))"
            guard let handler = c["handler"], let (name, after) = Evaluate.assign(handler, scope(c["state"]), value: c["value"]?.string) else {
                XCTFail("\(label): the handler did not run")
                continue
            }
            XCTAssertEqual(name, c["set"]?.string, label)
            XCTAssertTrue(same(toTagged(after), c["after"] ?? .null), "\(label): leaves \(toTagged(after)), expected \(String(describing: c["after"]))")
        }
    }

    @MainActor
    func testDisposedNativeMountIgnoresLateSDKResults() throws {
        let cases = try load("screens.json")["cases"]?.array ?? []
        let document = try XCTUnwrap(cases.first { $0["name"]?.string == "extension" }?["document"])
        var screen = try Screen(document: document, params: [:])
        let resolved = screen.resolve([])
        guard case .widget(let root) = resolved.tree.first,
              case .widget(let row) = root.children.first,
              case .widget(let dial) = row.children.first else { return XCTFail("missing dial") }
        let mount = NativeMount()
        func status(_ value: String) {
            mount.deliver { XCTAssertTrue(screen.dispatch(resolved, id: dial.id, event: "status", value: value)) }
        }
        status("Location permission denied")
        XCTAssertEqual(screen.state["status"]?.text, "Location permission denied")
        mount.dispose()
        status("Ready")
        XCTAssertEqual(screen.state["status"]?.text, "Location permission denied")
    }

    func testAdaptiveRowRetainsTypedStateAcrossSizeChanges() throws {
        let cases = try load("screens.json")["cases"]?.array ?? []
        let document = try XCTUnwrap(cases.first { $0["name"]?.string == "extension" }?["document"])
        var screen = try Screen(document: document, params: [:])
        let resolved = screen.resolve([])
        guard case .widget(let root) = resolved.tree.first,
              case .widget(let row) = root.children.first,
              case .widget(let dial) = row.children.first else { return XCTFail("missing dial") }
        XCTAssertFalse(screen.dispatch(resolved, id: dial.id, event: "change", value: "NaN"))
        XCTAssertTrue(screen.dispatch(resolved, id: dial.id, event: "change", value: "3"))
        for (compact, large, vertical) in [(true, false, true), (false, false, false), (false, true, true), (true, false, true)] {
            guard case .widget(let root) = screen.resolve([]).tree.first,
                  case .widget(let row) = root.children.first,
                  case .widget(let next) = row.children.first else { return XCTFail("lost dial") }
            XCTAssertEqual(row.stacks(compact: compact, largeText: large), vertical)
            XCTAssertFalse(root.stacks(compact: compact, largeText: large))
            XCTAssertEqual(next.id, dial.id)
            XCTAssertEqual(next.attrs["value-count"]?.number, 5)
        }
    }

    func testResponsiveScreen() throws {
        try checkResponsive("responsive.json", medium: 600, expanded: 840)
        try checkResponsive("responsive-custom.json", medium: 640, expanded: 1024)
    }

    private func checkResponsive(_ file: String, medium: Int, expanded: Int) throws {
        var screen = try Screen(document: load(file), params: [:])
        XCTAssertTrue(screen.dispatch(screen.resolve([], width: 390), id: "0.0.0.0", event: "click"))
        for (width, gap, count) in [(medium - 1, 8, 1), (medium, 16, 1), (expanded - 1, 16, 1), (expanded, 24, 2), (390, 8, 1)] {
            let result = screen.resolve([], width: width)
            guard case .widget(let root) = result.tree.first,
                  case .widget(let split) = root.children.first,
                  case .widget(let detail) = split.children.last else { return XCTFail("missing panes") }
            XCTAssertEqual(root.style["gap"]?.number, Double(gap))
            XCTAssertEqual(root.attr("title"), gap == 8 ? "narrow" : gap == 16 ? "middle" : "wide")
            XCTAssertTrue(split.has("open"))
            XCTAssertEqual(detail.children.count, count)
        }
        let result = screen.resolve([], width: 390)
        XCTAssertTrue(screen.dispatch(result, id: "0.0", event: "input", value: "false"))
        XCTAssertEqual(screen.state["shown"]?.text, "false")
    }

    func testScreens() throws {
        let cases = try load("screens.json")["cases"]?.array ?? []
        XCTAssertGreaterThanOrEqual(cases.count, 6)
        for c in cases {
            let name = c["name"]?.string ?? ""
            var params: [String: String] = [:]
            for (k, v) in c["params"]?.object ?? [:] { params[k] = v.string ?? "" }
            var screen = try Screen(document: c["document"] ?? .null, params: params)
            var data: [DataEntry] = []
            var resolved = screen.mounted(data)
            for (n, step) in (c["steps"]?.array ?? []).enumerated() {
                let label = "\(name), step \(n) (\(step["do"]?.string ?? "?"))"
                switch step["do"]?.string {
                case "open": break
                case "data":
                    data = (step["data"]?.array ?? []).map { entry in
                        let loaded: Loaded
                        if let message = entry["error"]?.string {
                            loaded = .failed(message)
                        } else {
                            loaded = .value(fromTagged(entry["value"] ?? .null))
                        }
                        return DataEntry(source: entry["source"]?.string ?? "", args: pairs(entry["args"]), loaded: loaded)
                    }
                case "event":
                    let handled = screen.dispatch(resolved, id: step["id"]?.string ?? "", event: step["event"]?.string ?? "", value: step["value"]?.string)
                    XCTAssertTrue(handled, "\(label): no handler on \(String(describing: step["id"]))")
                default:
                    XCTFail("\(label): unknown step")
                }
                resolved = screen.mounted(data)
                let state = JSON.object(screen.state.mapValues(toTagged))
                XCTAssertTrue(same(state, step["state"] ?? .null), "\(label): state is \(state), expected \(String(describing: step["state"]))")
                let got = json(resolved)
                let want = step["resolved"] ?? .null
                XCTAssertTrue(same(got["sources"] ?? .null, want["sources"] ?? .null), "\(label): sources are \(String(describing: got["sources"])), expected \(String(describing: want["sources"]))")
                let gotTree = got["tree"]?.array ?? []
                let wantTree = want["tree"]?.array ?? []
                XCTAssertEqual(gotTree.count, wantTree.count, "\(label): top-level nodes")
                for (g, w) in zip(gotTree, wantTree) where !same(g, w) {
                    XCTFail("\(label): the tree differs at \(firstDifference(g, w, at: "tree"))")
                }
            }
        }
    }

    /// Where two resolved nodes first differ, for a failure message.
    func firstDifference(_ got: JSON, _ want: JSON, at path: String) -> String {
        if case .object(let g) = got, case .object(let w) = want {
            for key in Set(g.keys).union(w.keys).sorted() {
                guard let a = g[key], let b = w[key] else { return "\(path).\(key): present on one side only" }
                if !same(a, b) { return firstDifference(a, b, at: "\(path).\(key)") }
            }
        }
        if case .array(let g) = got, case .array(let w) = want {
            if g.count != w.count { return "\(path): \(g.count) items, expected \(w.count)" }
            for (i, (a, b)) in zip(g, w).enumerated() where !same(a, b) {
                return firstDifference(a, b, at: "\(path)[\(i)]")
            }
        }
        return "\(path): \(got), expected \(want)"
    }

    func routes(_ j: JSON?) -> [Route] {
        (j?.array ?? []).map { r in
            Route(path: r["path"]?.string ?? "", params: (r["params"]?.array ?? []).compactMap(\.string), optional: (r["optional"]?.array ?? []).compactMap(\.string))
        }
    }

    func testRoutes() throws {
        let file = try load("routes.json")
        let plain = routes(file["routes"])
        let withRest = routes(file["routes_with_rest"])
        let targets = file["targets"]?.array ?? []
        XCTAssertGreaterThan(targets.count, 40)
        for t in targets {
            let current = t["current"]?.string ?? ""
            let href = t["href"]?.string ?? ""
            let got = json(Routes.target(plain, current: current, href: href), plain)
            XCTAssertTrue(same(got, t["target"] ?? .null), "`\(href)` from \(current): \(got), expected \(String(describing: t["target"]))")
            let gotRest = json(Routes.target(withRest, current: current, href: href), withRest)
            XCTAssertTrue(same(gotRest, t["with_rest"] ?? .null), "`\(href)` from \(current), with a catch-all: \(gotRest), expected \(String(describing: t["with_rest"]))")
        }
        for q in file["queries"]?.array ?? [] {
            let raw = q["raw"]?.string ?? ""
            let got = json(Routes.parseQuery(raw))
            XCTAssertTrue(same(got, q["pairs"] ?? .null), "query `\(raw)`: \(got), expected \(String(describing: q["pairs"]))")
        }
        for e in file["encoded"]?.array ?? [] {
            let got = Routes.formEncode(fields(e["pairs"]))
            XCTAssertEqual(got, e["text"]?.string, "encoding \(String(describing: e["pairs"]))")
        }
        for d in file["data_urls"]?.array ?? [] {
            var source: (name: String, args: [Pair])?
            if let s = d["source"], !s.isNull {
                source = (s["name"]?.string ?? "", pairs(s["args"]))
            }
            let got = Routes.dataURL(path: d["path"]?.string ?? "", query: fields(d["query"]), source: source)
            XCTAssertEqual(got, d["url"]?.string, "data URL for \(String(describing: d["path"]))")
        }
    }

    func testADocumentFromAnotherVersionIsRefused() throws {
        let newer = try JSON.parse(#"{"v":3,"state":{},"style":[],"tree":[]}"#)
        XCTAssertThrowsError(try Screen(document: newer, params: [:])) { error in
            XCTAssertTrue("\(error)".contains("version 3"), "\(error)")
        }
        let unversioned = try JSON.parse(#"{"state":{},"tree":[]}"#)
        XCTAssertThrowsError(try Screen(document: unversioned, params: [:]))
    }

    func testJSONReadsEscapesAndSurrogatePairs() throws {
        let j = try JSON.parse(#"{"a":"line\nbreak \u00e9 \ud83d\ude00 \"q\" \\ \/","n":[1,-2.5,1e3,0.1]}"#)
        XCTAssertEqual(j["a"]?.string, "line\nbreak é 😀 \"q\" \\ /")
        XCTAssertEqual(j["n"], .array([.number(1), .number(-2.5), .number(1000), .number(0.1)]))
        XCTAssertThrowsError(try JSON.parse("{\"a\":1,}"))
        XCTAssertThrowsError(try JSON.parse("[1 2]"))
        XCTAssertThrowsError(try JSON.parse("{} x"))
    }
}
