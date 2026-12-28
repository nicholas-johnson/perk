import Foundation
import Observation

/// The document schema this runtime reads.
public let documentVersion = 2

/// Each appearance gets a fresh mount. An SDK may retain its last callback
/// even after cancellation. Never forward it to a later view at the same id.
@MainActor
public final class NativeMount {
    private var active = true
    public init() {}
    public func dispose() { active = false }
    public func deliver(_ event: () -> Void) {
        if active { event() }
    }
}

/// What a `<DataSource>` has to show.
public enum Loaded: Sendable {
    case value(Val)
    /// The request failed. The message is shown beside a Retry button.
    case failed(String)
}

/// A named value with optional text: one argument of a source.
public struct Pair: Equatable, Sendable {
    public let name: String
    /// `nil` for a value that is `null` or `undefined`.
    public let text: String?

    public init(_ name: String, _ text: String?) {
        self.name = name
        self.text = text
    }

    public static func == (a: Pair, b: Pair) -> Bool {
        guard sameText(a.name, b.name) else { return false }
        switch (a.text, b.text) {
        case (nil, nil): return true
        case (let x?, let y?): return sameText(x, y)
        default: return false
        }
    }
}

/// One source's answer, for the arguments it was asked with. A source whose
/// arguments have since changed has no entry, and shows as loading.
public struct DataEntry: Sendable {
    public let source: String
    public let args: [Pair]
    public let loaded: Loaded

    public init(source: String, args: [Pair], loaded: Loaded) {
        self.source = source
        self.args = args
        self.loaded = loaded
    }
}

/// A `<DataSource>` the screen reached, with the arguments it has now.
public struct SourceRequest: Equatable, Sendable {
    public let name: String
    /// `server` or `client`.
    public let load: String
    public let args: [Pair]

    /// Local owner. Only name and arguments go over HTTP.
    public var instance: String
    public var poll: Int?
    public var debounce = 0
    public var hideStale = false
    public var status: String?

    public init(name: String, load: String, args: [Pair]) {
        self.name = name
        self.instance = name
        self.load = load
        self.args = args
    }
}

/// A widget as it is drawn now.
public struct ResolvedWidget: Sendable {
    /// `Button`, `Text`, and so on.
    var listSources: Set<String> = []
    public let widget: String
    /// The widget's position in the document. It is the same from one
    /// resolve to the next, so a view keeps its focus and scroll position.
    public let id: String
    /// NativeView values preserve scalar types. Map markers and Chart values keep JSON. Picker options and Chart labels preserve string arrays. Other attributes are flags or strings.
    public let attrs: [String: JSON]

    public func stacks(compact: Bool, largeText: Bool) -> Bool {
        has("adaptive") && (compact || largeText)
    }
    public let style: [String: JSON]
    /// The events this widget handles, sorted: `click`, `input`.
    public let on: [String]
    /// What a `<Button action>` posts. `nil` when it wrote no `fields`.
    public let fields: [Pair]?
    private let contents: [ResolvedNode]
    // A mounted list keeps its identity vector across point edits. Snapshot
    // consumers can still ask for the current flat tree explicitly.
    public internal(set) var listRows: [ResolvedRow]?
    fileprivate var version: UUID?
    fileprivate var listInputs: [JSON]?
    public var children: [ResolvedNode] { listRows?.map(\.node) ?? contents }

    init(widget: String, id: String, attrs: [String: JSON], style: [String: JSON],
         on: [String], fields: [Pair]?, children: [ResolvedNode]) {
        self.widget = widget
        self.id = id
        self.attrs = attrs
        self.style = style
        self.on = on
        self.fields = fields
        self.contents = children
    }

    /// An attribute's text. A bare attribute has none.
    public func attr(_ name: String) -> String? {
        attrs[name]?.string
    }

    /// True when the attribute is present at all.
    public func has(_ name: String) -> Bool {
        attrs[name] != nil
    }

    public func handles(_ event: String) -> Bool {
        on.contains(event)
    }
}

public enum ResolvedNode: Sendable {
    case text(String)
    case widget(ResolvedWidget)
    /// A source that has not answered yet.
    case loading(source: String, id: String)
    /// A source that failed.
    case failed(source: String, message: String, id: String)
}

/// A screen as it is drawn now.
public struct Resolved: Sendable {
    /// Widgets and text, top down.
    public var tree: [ResolvedNode] = []
    public var services: [ResolvedWidget] = []
    /// Every `<DataSource>` the tree reached, sorted by name.
    public var sources: [SourceRequest] = []
    var handlers: [String: Bound] = [:]
    var lists: [String: ResolvedWidget] = [:]
    var reusedLists = 0
    var reusedRows = 0
    var visitedRows = 0
    var renderedRows = 0
    fileprivate var rows: [String: [String: ResolvedRow]] = [:]

    func handler(_ id: String) -> Bound? {
        if let start = id.firstIndex(of: "["), let end = id.firstIndex(of: "]"), start < end,
           let row = rows[String(id[..<start])]?[String(id[id.index(after: start)..<end])] {
            return row.snapshot.handlers[id]
        }
        return handlers[id]
    }
    var active: Set<String> = []
    var suspended: [String] = []

    public init() {}
}

/// A handler attached to a resolved widget, with the names around it.
struct Bound: Sendable {
    let handler: JSON
    let bindings: [(String, Val)]
    var actionKey:String? = nil
    var busy:String? = nil
    var delivery: String = "drop"
}

public struct ScreenError: Error, CustomStringConvertible {
    public let description: String
}

/// The whitespace a template collapses. A no-break space is not in the set.
func isLayoutSpace(_ c: Unicode.Scalar) -> Bool {
    c == " " || c == "\t" || c == "\n" || c == "\r" || c == "\u{0C}"
}

/// Runs of layout whitespace become one space, and the ends are trimmed,
/// as a browser lays out text.
func collapse(_ run: String) -> String {
    var out = String.UnicodeScalarView()
    var pending = false
    for c in run.unicodeScalars {
        if isLayoutSpace(c) {
            pending = !out.isEmpty
        } else {
            if pending {
                out.append(" ")
                pending = false
            }
            out.append(c)
        }
    }
    return String(out)
}

/// One screen on the navigation stack: a document, its `$state` and the
/// route parameters it was opened with.
public struct Screen {
    public let document: JSON
    var mediumWidth: Double { document["breakpoints"]?["medium"]?.number ?? 600 }
    var expandedWidth: Double { document["breakpoints"]?["expanded"]?.number ?? 840 }
    public private(set) var state: [String: Val]
    fileprivate var versions: [String: ListVersion] = [:]
    public let params: [String: String]

    /// A screen as it is when the app arrives at it: every `$state` at its
    /// initial value.
    public init(document: JSON, params: [String: String]) throws {
        let v = document["v"]?.number
        if v != 1 && v != Double(documentVersion) {
            let found = v.map { Val.numberToString($0) } ?? "none"
            throw ScreenError(description: "this screen is document version \(found), and this runtime reads version \(documentVersion)")
        }
        let scope = Scope(state: [:], params: params)
        var state: [String: Val] = [:]
        for (name, expr) in document["state"]?.object ?? [:] {
            state[name] = Evaluate.eval(expr, scope)
        }
        self.document = document
        self.state = state
        self.params = params
    }

    /// The widget tree for the current state and the data loaded so far.
    public func resolve(_ data: [DataEntry], width: Int = 0) -> Resolved {
        rendering(data, width: width, previous: nil, changed: [])
    }

    private func rendering(_ data: [DataEntry], width: Int, previous: Resolved?, changed: Set<String>) -> Resolved {
        var resolver = Resolver(screen: self, data: data, width: width, previous: previous, changed: changed)
        let points = Double(width)
        let viewport = Val.obj([
            "width": .num(points), "compact": .bool(points < mediumWidth),
            "medium": .bool(points >= mediumWidth && points < expandedWidth), "expanded": .bool(points >= expandedWidth)
        ])
        var bindings: [(String, Val)] = [("viewport", viewport)]
        let tree = resolver.children(document["tree"], &bindings, "")
        resolver.out.tree = tree
        resolver.out.sources.sort { $0.name.utf8.lexicographicallyPrecedes($1.name.utf8) }
        return resolver.out
    }

    private var records: [String: String] = [:]
    private(set) var mounts: [String: UUID] = [:]

    /// Keep drafts while a source is hidden during refresh. Removal ends the
    /// mount even when a later row has exactly the same key.
    mutating func mounted(_ data: [DataEntry], width: Int = 0, previous: Resolved? = nil, changed: Set<String> = []) -> Resolved {
        let next = rendering(data, width: width, previous: previous, changed: changed)
        for key in mounts.keys where !next.active.contains(key) {
            let path = key.drop(while: { $0 != "@" }).dropFirst()
            if next.suspended.contains(where: { path.hasPrefix($0) }) { continue }
            mounts.removeValue(forKey: key)
            state.removeValue(forKey: key)
            records.removeValue(forKey: key)
        }
        for key in next.active where mounts[key] == nil { mounts[key] = UUID() }
        return next
    }

    mutating func initialise(_ resolved: Resolved) -> Bool {
        var changed = false
        func visit(_ nodes: [ResolvedNode]) {
            for case .widget(let widget) in nodes {
                if widget.widget == "TextField", let record = widget.attr("record"), !record.isEmpty,
                   let bound = resolved.handler(widget.id + " input"), let base = bound.handler["set"]?.string,
                   case let name = Scope(state: state, params: params, bindings: bound.bindings).slot(base),
                   records[name] != record {
                    records[name] = record
                    set(name, .str(widget.attr("initial") ?? ""))
                    changed = true
                }
                if widget.listRows == nil { visit(widget.children) }
            }
        }
        visit(resolved.tree)
        return changed
    }

    mutating func set(_ name: String, _ value: Val, version: ListVersion? = nil) {
        if state[name] != nil || mounts[name] != nil {
            state[name] = value
            versions[name] = version
        }
    }

    /// Runs the handler for `event` on the widget `id` of `resolved`.
    /// Returns false when that widget has no such handler.
    public mutating func dispatch(_ resolved: Resolved, id: String, event: String, value: String? = nil) -> Bool {
        guard let bound = resolved.handler(id + " " + event) else { return false }
        var updated = state
        for step in bound.handler["steps"]?.array ?? [bound.handler] {
            let scope = Scope(state: updated, params: params, bindings: bound.bindings)
            guard let (name, next) = Evaluate.assign(step, scope, value: value) else { return false }
            updated[name] = next
        }
        for step in bound.handler["steps"]?.array ?? [bound.handler] {
            if let name = step["set"]?.string { versions[name] = nil }
        }
        state = updated
        return true
    }
}

// Only the producer of a snapshot can certify a one-key change. Missed
// revisions, new owners and replacements deliberately break the chain.
struct ListVersion: Sendable {
    let id = UUID()
    var previous: UUID?
    var key: String?

    func editing(_ key: String?) -> Self { Self(previous: id, key: key) }
}

private struct RowSnapshot: Sendable {
    let inputs: [JSON]
    let pieces: [Piece]
    let handlers: [String: Bound]

    var empty: Bool {
        pieces.allSatisfy { piece in
            if case .text(let s) = piece { return collapse(s).isEmpty }
            return false
        }
    }

    var widget: ResolvedWidget? {
        var result: ResolvedWidget?
        for piece in pieces {
            switch piece {
            case .text(let s) where collapse(s).isEmpty: continue
            case .node(.widget(let w)) where result == nil: result = w
            default: return nil
            }
        }
        return result
    }
}

/// The observation boundary for a single mounted List row. The lock keeps a
/// node and its event bindings together for readers of a Sendable tree.
public final class ResolvedRow: Observable, Identifiable, @unchecked Sendable {
    public let id: String
    fileprivate let position: Int
    private let observation = ObservationRegistrar()
    private let lock = NSLock()
    private var value: RowSnapshot
    fileprivate var snapshot: RowSnapshot { lock.withLock { value } }
    public var node: ResolvedNode {
        observation.access(self, keyPath: \.node)
        return .widget(snapshot.widget!)
    }

    fileprivate init(_ row: RowSnapshot, at position: Int) {
        self.position = position
        id = row.widget?.id ?? ""
        value = row
    }

    fileprivate func replace(_ row: RowSnapshot) {
        observation.withMutation(of: self, keyPath: \.node) {
            lock.withLock { value = row }
        }
    }
}

private func rowKey(_ value: String) -> String {
    value.replacingOccurrences(of: "%", with: "%25")
        .replacingOccurrences(of: "[", with: "%5B")
        .replacingOccurrences(of: "]", with: "%5D")
}

private enum Piece: Sendable {
    case text(String)
    case node(ResolvedNode)
}

private struct Resolver {
    let screen: Screen
    let data: [DataEntry]
    let width: Int
    let previous: Resolved?
    let changed: Set<String>
    var out = Resolved()

    // Only cache keyed rows whose complete render inputs can be captured.
    // Mounts, nested data sources and presentations have their own lifetimes.
    private func rowInputs(_ node: JSON, excluding source: String? = nil) -> [JSON]? {
        var inputs: [JSON] = [.number(Double(width))]
        func collect(_ n: JSON) -> Bool {
            if let object=n.object {
                if object["scope"] != nil || object["source"] != nil ||
                    ["Dialog","Disclosure","Sheet","List","Service","Effect","Appearance"].contains(object["widget"]?.string ?? "") {return false}
                if source != nil && (object["widget"]?.string == "Preference" || object["attrs"]?["record"] != nil) { return false }
                if let name = n["path"]?.array?.first?.string, let value = screen.state[name] {
                    if name == source { return false }
                    inputs.append(value.json)
                }
                return object.values.allSatisfy(collect)
            }
            return n.array?.allSatisfy(collect) ?? true
        }
        return collect(node) ? inputs : nil
    }

    // Only an input-only pass can reuse a list. A source reply, viewport
    // change or mount transition always gets a complete evaluation.
    private func depends(_ node: JSON) -> Bool {
        switch node {
        case .object(let o):
            if o["scope"] != nil || ["Sheet","Dialog","Disclosure","Service","Effect","Appearance"].contains(o["widget"]?.string ?? "") { return true }
            if let key = o["path"]?.array?.first?.string, changed.contains(key) { return true }
            return o.values.contains(where: depends)
        case .array(let a): return a.contains(where: depends)
        default: return false
        }
    }

    func eval(_ expr: JSON?, _ bindings: [(String, Val)]) -> Val {
        Evaluate.eval(expr, Scope(state: screen.state, params: screen.params, bindings: bindings))
    }

    /// The entries of `args` and `fields`, each with its text.
    func pairs(_ entries: JSON?, _ bindings: [(String, Val)]) -> [Pair] {
        (entries?.array ?? []).map { entry in
            let v = eval(entry["value"], bindings)
            let text: String?
            switch v {
            case .null, .undefined: text = nil
            default: text = v.text
            }
            return Pair(entry["name"]?.string ?? "", text)
        }
    }

    /// Resolves a list of nodes and joins the text between widgets.
    mutating func children(_ nodes: JSON?, _ bindings: inout [(String, Val)], _ prefix: String) -> [ResolvedNode] {
        var pieces: [Piece] = []
        self.nodes(nodes, &bindings, prefix, &pieces)
        var out: [ResolvedNode] = []
        var run = ""
        func flush() {
            let text = collapse(run)
            if !text.isEmpty { out.append(.text(text)) }
            run = ""
        }
        for piece in pieces {
            switch piece {
            case .text(let t): run += t
            case .node(let n):
                flush()
                out.append(n)
            }
        }
        flush()
        return out
    }

    private mutating func nodes(_ nodes: JSON?, _ bindings: inout [(String, Val)], _ prefix: String, _ out: inout [Piece]) {
        for (i, node) in (nodes?.array ?? []).enumerated() {
            let path = prefix.isEmpty ? String(i) : "\(prefix).\(i)"
            self.node(node, &bindings, path, &out)
        }
    }

    private mutating func node(_ node: JSON, _ bindings: inout [(String, Val)], _ path: String, _ out: inout [Piece]) {
        if let locals = node["scope"]?.array {
            let depth = bindings.count
            for name in locals.compactMap(\.string) {
                let key = name + "@" + path
                self.out.active.insert(key)
                bindings.append(("@" + name, .str(key)))
            }
            nodes(node["children"], &bindings, path, &out)
            bindings.removeLast(bindings.count - depth)
        } else if let t = node["text"]?.string {
            out.append(.text(t))
        } else if let expr = node["expr"] {
            out.append(.text(eval(expr, bindings).text))
        } else if let arms = node["if"]?.array {
            for (n, arm) in arms.enumerated() where eval(arm["when"], bindings).truthy {
                nodes(arm["then"], &bindings, "\(path):\(n)", &out)
                return
            }
            if let otherwise = node["else"] {
                nodes(otherwise, &bindings, "\(path):\(arms.count)", &out)
            }
        } else if let list = node["each"] {
            guard case .list(let items) = eval(list, bindings) else { return }
            let depth = bindings.count
            var seen = Set<String>()
            let inputs = depth==1 && node["key"]?.isNull==false ? rowInputs(node["body"] ?? .null) : nil
            for (n, item) in items.enumerated() {
                self.out.visitedRows += 1
                bindings.append((node["item"]?.string ?? "", item))
                if let index = node["index"]?.string {
                    bindings.append((index, .num(Double(n))))
                }
                var key = String(n)
                if let k = node["key"], !k.isNull {
                    key = eval(k, bindings).text
                }
                key = rowKey(key)
                guard !key.isEmpty, seen.insert(key).inserted else {
                    out.append(.text(key.isEmpty ? "Missing row key" : "Duplicate row key: " + key))
                    bindings.removeLast(bindings.count - depth)
                    continue
                }
                bindings.append(("#", .str(key)))
                let rowPath="\(path)[\(key)]"
                if let inputs {
                    let slot = resolveRow(node, path, key, item, n, inputs, &bindings)
                    self.out.rows[path, default: [:]][key] = slot
                    out.append(contentsOf: slot.snapshot.pieces)
                } else {
                    self.out.renderedRows += 1
                    nodes(node["body"], &bindings, rowPath, &out)
                }
                bindings.removeLast(bindings.count - depth)
            }
        } else if let source = node["source"]?.string {
            let args = pairs(node["args"], bindings)
            let scope = Scope(state: screen.state, params: screen.params, bindings: bindings)
            let target = scope.instance(node["instance"]?.string ?? source)
            let loaded = data.first { sameText($0.source, target) && $0.args == args }?.loaded
            let current: Val
            if case .value(let v) = loaded { current = v } else { current = .undefined }
            bindings.append((node["bind"]?.string ?? "data", current))
            var request = SourceRequest(name: source, load: node["load"]?.string ?? "server", args: args)
            request.instance = target
            request.hideStale = node["hideStale"]?.bool == true
            request.status = node["status"]?.string.map(scope.slot)
            if let poll = node["poll"] {
                let value = poll.number.map(Val.num) ?? eval(poll, bindings)
                if case .num(let n) = value, let seconds = Int(exactly: n), (1...86400).contains(seconds) {
                    request.poll = seconds
                }
            }
            request.debounce = Int(node["debounce"]?.number ?? 0)
            self.out.sources.append(request)
            switch loaded {
            case .value: nodes(node["children"], &bindings, path, &out)
            case .failed(let message):
                self.out.suspended.append(path + ".")
                out.append(.node(.failed(source: target, message: message, id: path)))
            case nil:
                self.out.suspended.append(path + ".")
                out.append(.node(.loading(source: target, id: path)))
            }
            bindings.removeLast()
        } else if let widget = node["widget"]?.string {
            let cacheable = widget == "List" && !bindings.contains { $0.0 == "#" || $0.0.hasPrefix("@") }
            if cacheable, !changed.isEmpty, let previous, let prior = previous.lists[path], !depends(node),
               self.out.sources.allSatisfy({ previous.sources.contains($0) }) {
                self.out.reusedLists += 1
                for (group,rows) in previous.rows where group.hasPrefix(path+".") {self.out.rows[group]=rows}
                self.out.lists[path] = prior
                for (id, handler) in previous.handlers where id.hasPrefix(path + ".") || id.hasPrefix(path + " ") {
                    self.out.handlers[id] = handler
                }
                self.out.sources.append(contentsOf: previous.sources.filter { prior.listSources.contains($0.instance) })
                self.out.suspended.append(contentsOf: previous.suspended.filter { $0.hasPrefix(path + ".") })
                out.append(.node(.widget(prior)))
                return
            }
            let count = self.out.sources.count
            var resolved = self.widget(widget, node, &bindings, path)
            if cacheable {
                resolved.listSources = Set(self.out.sources.dropFirst(count).map(\.instance))
                self.out.lists[path] = resolved
            }
            if ["Service", "Effect", "Appearance"].contains(widget) {
                self.out.services.append(resolved)
            } else {
                out.append(.node(.widget(resolved)))
            }
        }
    }

    private mutating func resolveRow(_ loop: JSON, _ path: String, _ key: String, _ item: Val, _ index: Int,
                                     _ inputs: [JSON], _ bindings: inout [(String, Val)]) -> ResolvedRow {
        var values = inputs
        values.append(item.json)
        if loop["index"]?.string != nil { values.append(.number(Double(index))) }
        if let cached = previous?.rows[path]?[key]?.snapshot, cached.inputs == values {
            out.reusedRows += 1
            return ResolvedRow(cached, at: index)
        }
        out.renderedRows += 1
        var renderer = Resolver(screen: screen, data: data, width: width, previous: nil, changed: [])
        var pieces: [Piece] = []
        renderer.nodes(loop["body"], &bindings, "\(path)[\(key)]", &pieces)
        return ResolvedRow(RowSnapshot(inputs: values, pieces: pieces, handlers: renderer.out.handlers), at: index)
    }

    // One direct keyed loop, optionally beside empty groups such as sync
    // conflicts. Changing membership, order, viewport or shared inputs falls
    // back to the regular loop, which can still reuse individual snapshots.
    private mutating func indexedList(_ node: JSON, _ bindings: inout [(String, Val)], _ path: String,
                                      _ base: ResolvedWidget) -> ResolvedWidget? {
        guard bindings.count == 1, let children = node["children"]?.array else { return nil }
        var candidate: (group: String, loop: JSON)?
        for (i, child) in children.enumerated() {
            if let text = child["text"]?.string, collapse(text).isEmpty { continue }
            guard let expr = child["each"], case .list(let items) = eval(expr, bindings) else { return nil }
            if items.isEmpty { continue }
            guard candidate == nil else { return nil }
            candidate = ("\(path).\(i)", child)
        }
        guard let (group, loop) = candidate,
              let source = loop["each"]?["path"]?.array, source.count == 1,
              let name = source.first?.string, let version = screen.versions[name],
              let itemName = loop["item"]?.string,
              loop["key"]?["path"] == .array([.string(itemName), .string("id")]),
              case .list(let items) = screen.state[name],
              let inputs = rowInputs(loop["body"] ?? .null, excluding: name) else { return nil }
        var list = base
        list.version = version.id
        list.listInputs = inputs
        if let prior = previous?.lists[path], let slots = prior.listRows, prior.listInputs == inputs,
           let rows = previous?.rows[group], rows.count == items.count {
            if prior.version == version.id {
                out.reusedLists += 1
                out.rows[group] = rows
                list.listRows = slots
                return list
            }
            if prior.version == version.previous, let id = version.key, let slot = rows[rowKey(id)],
               !slot.id.isEmpty, sameText(items[slot.position].get("id").text, id) {
                out.visitedRows += 1
                let index = slot.position, item = items[index], key = rowKey(id)
                var scope = bindings + [(itemName, item)]
                if let name = loop["index"]?.string { scope.append((name, .num(Double(index)))) }
                scope.append(("#", .str(key)))
                let next = resolveRow(loop, group, key, item, index, inputs, &scope)
                if next.id == slot.id {
                    slot.replace(next.snapshot)
                    out.rows[group] = rows
                    list.listRows = slots
                    return list
                }
            }
        }
        let flat = self.children(node["children"], &bindings, path)
        if let rows = out.rows[group], rows.count == items.count,
           rows.values.allSatisfy({ !$0.id.isEmpty || $0.snapshot.empty }) {
            var slots = [ResolvedRow?](repeating: nil, count: items.count)
            for slot in rows.values where !slot.id.isEmpty { slots[slot.position] = slot }
            list.listRows = slots.compactMap { $0 }
            return list
        }
        return ResolvedWidget(widget: base.widget, id: path, attrs: base.attrs, style: base.style,
                              on: base.on, fields: base.fields, children: flat)
    }

    private mutating func widget(_ widget: String, _ node: JSON, _ bindings: inout [(String, Val)], _ path: String) -> ResolvedWidget {
        var attrs: [String: JSON] = [:]
        for (name, value) in node["attrs"]?.object ?? [:] {
            if value == .bool(true) {
                attrs[name] = .bool(true)
            } else if let parts = value["parts"]?.array {
                var s = ""
                for part in parts {
                    if let t = part["text"]?.string {
                        s += t
                    } else {
                        s += eval(part["expr"], bindings).text
                    }
                }
                attrs[name] = .string(s)
            } else {
                let v = eval(value, bindings)
                if widget == "Preference", name == "value" {
                    attrs[name] = .string(v.text)
                    continue
                }
                if name == "markers" || name == "values" || name == "commands" {attrs[name] = v.json; continue}
                if (name == "options" || name == "labels"), case .list(let values) = v {
                    let strings = values.compactMap { item -> JSON? in
                        guard case .str(let text) = item else { return nil }
                        return .string(text)
                    }
                    if strings.count == values.count {
                        attrs[name] = .array(strings)
                        continue
                    }
                }
                if widget == "NativeView" || widget == "Service", name.hasPrefix("value-") {
                    switch v {
                    case .num(let n) where n.isFinite: attrs[name] = .number(n)
                    case .str(let s): attrs[name] = .string(s)
                    case .bool(let b): attrs[name] = .bool(b)
                    case .list, .obj: attrs[name] = v.json
                    default: break
                    }
                    continue
                }
                switch v {
                case .null, .undefined, .bool(false): break
                case .bool(true): attrs[name] = .bool(true)
                default: attrs[name] = .string(v.text)
                }
            }
        }

        let scope = Scope(state: screen.state, params: screen.params, bindings: bindings)
        for key in ["refresh", "invalidate", "more", "result", "reset", "busy"] {
            if let value = attrs[key]?.string {
                attrs[key] = .string((key == "result" || key == "reset" || key == "busy") ? scope.slot(value) : scope.instance(value))
            }
        }
        for (key, schema) in node["propTypes"]?.object ?? [:] {
            if let invalid = schema.invalidPath(attrs[key], key) {
                attrs["invalidProperty"] = .string(invalid)
                break
            }
        }

        // Rules that name only the widget, then rules that name its class.
        let cls = attrs["class"]?.string
        var style: [String: JSON] = [:]
        let rules = node["localStyle"]?.array ?? screen.document["style"]?.array ?? []
        for withClass in [false, true] {
            for rule in rules where rule["widget"]?.string == widget {
                if (rule["minWidth"]?.number ?? 0) > Double(width) { continue }
                let ruleClass = rule["class"]?.string
                let applies: Bool
                if withClass {
                    applies = cls.flatMap { c in ruleClass.map { sameText($0, c) } } ?? false
                } else {
                    applies = ruleClass == nil
                }
                if applies {
                    for (k, v) in rule["decls"]?.object ?? [:] {
                        style[k] = v
                    }
                }
            }
        }

        var on: [String] = []
        for (event, handler) in node["on"]?.object ?? [:] {
            on.append(event)
            out.handlers[path + " " + event] = Bound(handler: handler, bindings: bindings, actionKey:attrs["key"]?.string, busy:attrs["busy"]?.string, delivery: attrs["delivery"]?.string ?? (["Service","Effect","WebView"].contains(widget) ? "queue" : "drop"))
        }
        on.sort()

        if attrs["command"] != nil {
            var body: [String: JSON] = [:]
            for entry in node["fields"]?.array ?? [] {
                if let name = entry["name"]?.string {
                    body[name] = eval(entry["value"], bindings).json
                }
            }
            attrs["body"] = .object(body)
        }
        var fields: [Pair]?
        if node["fields"] != nil {
            // A form has no way to send `null`, so such a field is left out.
            fields = pairs(node["fields"], bindings).filter { $0.text != nil }
        }
        let hidden = ["Sheet", "Dialog", "Disclosure"].contains(widget) && attrs["open"] == nil
        let editor = !hidden && ["Sheet","Dialog","Disclosure"].contains(widget)
        if editor {
            let key = "$editor@" + path
            self.out.active.insert(key)
            bindings.append(("@$editor", .str(key)))
        }
        if attrs["command"] != nil, let owner = bindings.last(where: { $0.0 == "@$editor" }) { attrs["$owner"] = owner.1.json }
        defer { if editor { bindings.removeLast() } }
        if widget == "List" {
            let base = ResolvedWidget(widget: widget, id: path, attrs: attrs, style: style, on: on, fields: fields, children: [])
            if let list = indexedList(node, &bindings, path, base) { return list }
        }
        let children = hidden ? [] : self.children(node["children"], &bindings, path)
        return ResolvedWidget(widget: widget, id: path, attrs: attrs, style: style, on: on, fields: fields, children: children)
    }
}
