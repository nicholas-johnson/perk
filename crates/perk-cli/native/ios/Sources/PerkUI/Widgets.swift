#if canImport(UIKit)
import PerkCore
import SwiftUI

extension ResolvedNode {
    /// A stable name for this node among its siblings, so SwiftUI keeps a
    /// view's focus and scroll position from one resolve to the next.
    func key(_ index: Int) -> String {
        switch self {
        case .text: return "text \(index)"
        case .widget(let w): return w.id
        case .loading(_, let id): return "loading \(id)"
        case .failed(_, _, let id): return "failed \(id)"
        }
    }
}

/// A list of nodes, one view each.
struct Nodes: View {
    let nodes: [ResolvedNode]

    var body: some View {
        ForEach(keyed) { item in
            NodeView(node: item.node)
        }
    }

    private var keyed: [Keyed] {
        var seen: [String: Int] = [:]
        return nodes.indices.map { i in
            var key = nodes[i].key(i)
            // Two items of an `{#each}` can share a key. Views cannot.
            let count = seen[key, default: 0]
            seen[key] = count + 1
            if count > 0 { key += " again \(count)" }
            return Keyed(id: key, node: nodes[i])
        }
    }
}

private struct Keyed: Identifiable {
    let id: String
    let node: ResolvedNode
}

struct NodeView: View {
    let node: ResolvedNode
    @Environment(ScreenSession.self) private var session

    var body: some View {
        switch node {
        case .text(let text):
            Text(text)
        case .widget(let w):
            WidgetView(w: w)
        case .loading:
            ProgressView()
                .frame(maxWidth: .infinity)
                .padding(.vertical, 12)
                .accessibilityLabel("Loading")
        case .failed(let source, let message, _):
            VStack(spacing: 8) {
                Text(message)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                Button("Retry") { session.retry(source: source) }
                    .buttonStyle(.bordered)
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 12)
        }
    }
}

struct WidgetView: View {
    let w: ResolvedWidget

    var body: some View {
        switch w.widget {
        case "Preference": EmptyView()
        case "Text": TextWidget(w: w)
        case "Button": ButtonWidget(w: w)
        case "TextField": FieldWidget(w: w)
        case "Image": ImageWidget(w: w)
        case "Row": RowWidget(w: w)
        case "List": ListWidget(w: w)
        case "Scroll": ScrollWidget(w: w)
        #if PERK_WEB
        case "WebView": WebSurface(w: w)
        #endif
        default: Line(w: w, vertical: true)
        }
    }
}

/// The text a widget holds, joined. `<Text>` takes text only.
private func text(of w: ResolvedWidget) -> String {
    w.children.compactMap { node -> String? in
        if case .text(let t) = node { return t }
        return nil
    }.joined(separator: " ")
}

/// `<Stack>` and `<Row>`: children in a line.
struct Line: View {
    let w: ResolvedWidget
    let vertical: Bool
    @Environment(\.flexParent) private var parent

    var body: some View {
        let style = Style(w)
        // A stack stretches its children across. A row centres them.
        let align = style.word("align") ?? (vertical ? "stretch" : "center")
        let grows = style.grow > 0
        let fillWidth = style.number("width") != nil || (parent.vertical ? parent.stretch : grows)
        let fillHeight = style.number("height") != nil || (parent.vertical ? grows : parent.stretch)
        Flex(vertical: vertical, gap: style.gap, align: align, justify: style.word("justify") ?? "start", fillWidth: fillWidth, fillHeight: fillHeight) {
            Nodes(nodes: w.children)
                .environment(\.flexParent, FlexParent(vertical: vertical, stretch: align == "stretch"))
        }
        // `align` on a container places its children, so it is not also
        // read as the container's own place in its frame.
        .modifier(Styled(style: style.without("align")))
    }
}

struct RowWidget: View {
    let w: ResolvedWidget
    @Environment(ScreenSession.self) private var session
    @Environment(AppModel.self) private var app
    @Environment(\.inList) private var inList

    var body: some View {
        if let href = w.attr("href") {
            Button {
                app.open(href, from: session)
            } label: {
                HStack(spacing: 8) {
                    Line(w: w, vertical: false)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    if inList {
                        Image(systemName: "chevron.forward")
                            .font(.footnote.weight(.semibold))
                            .foregroundStyle(.tertiary)
                            .accessibilityHidden(true)
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .layoutValue(key: GrowKey.self, value: Style(w).grow)
        } else {
            Line(w: w, vertical: false)
        }
    }
}

struct TextWidget: View {
    let w: ResolvedWidget

    var body: some View {
        let style = Style(w)
        Text(text(of: w))
            .multilineTextAlignment(alignment(style))
            .modifier(Styled(style: style))
    }

    private func alignment(_ style: Style) -> TextAlignment {
        switch style.word("align") {
        case "center": return .center
        case "end": return .trailing
        default: return .leading
        }
    }
}

struct ButtonWidget: View {
    let w: ResolvedWidget
    @Environment(ScreenSession.self) private var session
    @Environment(AppModel.self) private var app
    @Environment(\.flexParent) private var parent

    var body: some View {
        let style = Style(w)
        let posts = w.attr("action") != nil
        let width = style.number("width")
        let height = style.number("height")
        let wide = width == nil && (parent.vertical ? parent.stretch : style.grow > 0)
        Button(action: press) {
            label
                // The button's colour is its tint, which the look applies.
                .modifier(TextStyle(style: style.without("color")))
                .padding(style.padding)
                .frame(width: width, height: height)
                .frame(maxWidth: wide ? .infinity : nil)
        }
        .modifier(ButtonLook(background: style.word("background"), color: style.color, radius: style.number("radius")))
        .disabled(w.has("disabled") || (posts && session.posting))
        .labelIfSet(w.attr("label"))
        .layoutValue(key: GrowKey.self, value: style.grow)
    }

    @ViewBuilder
    private var label: some View {
        if w.children.count == 1, case .text(let t) = w.children[0] {
            Text(t)
        } else {
            Flex(vertical: false, gap: Style(w).gap > 0 ? Style(w).gap : 6, align: "center") {
                Nodes(nodes: w.children)
                    .environment(\.flexParent, FlexParent(vertical: false, stretch: false))
            }
        }
    }

    private func press() {
        if w.handles("click") {
            session.send(id: w.id, event: "click")
        } else if let href = w.attr("href") {
            app.open(href, from: session)
        } else if let action = w.attr("action") {
            let fields = w.fields ?? []
            Task { await app.post(action: action, fields: fields, from: session) }
        }
    }
}

/// A button's look, from its `background`:
///
/// - none written: the system's bordered button
/// - `none`: text only
/// - `accent`, `danger`, `success`: the system's filled button, in that colour
/// - `surface`, `raised`: the bordered button
///
/// These are the system's own button styles, so a pressed, disabled or
/// high-contrast button looks the way the platform draws one.
private struct ButtonLook: ViewModifier {
    let background: String?
    let color: Color?
    let radius: CGFloat?

    func body(content: Content) -> some View {
        let shape: ButtonBorderShape = radius.map { .roundedRectangle(radius: $0) } ?? .automatic
        switch background {
        case "none":
            content.buttonStyle(.borderless).tint(color)
        case "accent":
            content.buttonStyle(.borderedProminent).buttonBorderShape(shape).foregroundIfSet(color)
        case "danger":
            content.buttonStyle(.borderedProminent).buttonBorderShape(shape).tint(.red).foregroundIfSet(color)
        case "success":
            content.buttonStyle(.borderedProminent).buttonBorderShape(shape).tint(.green).foregroundIfSet(color)
        default:
            content.buttonStyle(.bordered).buttonBorderShape(shape).tint(color)
        }
    }
}

struct FieldWidget: View {
    let w: ResolvedWidget
    @Environment(ScreenSession.self) private var session
    @State private var text = ""

    var body: some View {
        let value = w.attr("value") ?? ""
        field
            .textFieldStyle(.roundedBorder)
            .labelIfSet(w.attr("label") ?? w.attr("placeholder"))
            .modifier(Styled(style: Style(w)))
            .onAppear { text = value }
            .onChange(of: value) { _, now in
                // The screen changed the value: a handler, or a fresh start.
                if !sameText(now, text) { text = now }
            }
            .onChange(of: text) { _, now in
                if w.handles("input"), !sameText(now, w.attr("value") ?? "") {
                    session.send(id: w.id, event: "input", value: now)
                }
            }
    }

    @ViewBuilder
    private var field: some View {
        let placeholder = w.attr("placeholder") ?? ""
        switch w.attr("kind") {
        case "password":
            SecureField(placeholder, text: $text)
                .textContentType(.password)
        case "email":
            TextField(placeholder, text: $text)
                .keyboardType(.emailAddress)
                .textContentType(.emailAddress)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
        case "number":
            TextField(placeholder, text: $text)
                .keyboardType(.decimalPad)
        case "url":
            TextField(placeholder, text: $text)
                .keyboardType(.URL)
                .textContentType(.URL)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
        default:
            TextField(placeholder, text: $text)
        }
    }
}

struct ImageWidget: View {
    let w: ResolvedWidget
    @Environment(AppModel.self) private var app

    var body: some View {
        let style = Style(w)
        let alt = w.attr("alt") ?? ""
        AsyncImage(url: URL(string: app.client.url(w.attr("src") ?? ""))) { phase in
            switch phase {
            case .success(let image):
                image.resizable().scaledToFit()
            case .failure:
                Image(systemName: "photo")
                    .foregroundStyle(.tertiary)
            default:
                Color.clear
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: style.number("radius") ?? 0, style: .continuous))
        .modifier(Styled(style: style))
        // An image with no `alt` is decoration, and a screen reader skips it.
        .accessibilityHidden(alt.isEmpty)
        .accessibilityLabel(alt)
    }
}

private struct InListKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    /// True for a row of a `<List>`, which draws a chevron when it links.
    var inList: Bool {
        get { self[InListKey.self] }
        set { self[InListKey.self] = newValue }
    }
}

struct ListWidget: View {
    let w: ResolvedWidget
    @Environment(ScreenSession.self) private var session

    var body: some View {
        List {
            Nodes(nodes: w.children)
                .environment(\.flexParent, FlexParent(vertical: true, stretch: true))
                .environment(\.inList, true)
        }
        .scrollContentBackground(.hidden)
        .scrollDismissesKeyboard(.interactively)
        .refreshable { await session.refresh() }
        .modifier(Styled(style: Style(w), growsByDefault: true))
    }
}

struct ScrollWidget: View {
    let w: ResolvedWidget

    var body: some View {
        let style = Style(w)
        let align = style.word("align") ?? "stretch"
        ScrollView {
            Flex(vertical: true, gap: style.gap, align: align, justify: "start", fillWidth: true) {
                Nodes(nodes: w.children)
                    .environment(\.flexParent, FlexParent(vertical: true, stretch: align == "stretch"))
            }
            .padding(style.padding)
        }
        .scrollDismissesKeyboard(.interactively)
        // Padding sits inside the scrolling area, and `align` places the children.
        .modifier(Styled(style: style.without("padding", "align"), growsByDefault: true))
    }
}
#endif
