#if canImport(UIKit) || os(macOS)
import PerkCore
import SwiftUI
import UniformTypeIdentifiers
import ImageIO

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

    fileprivate var keyed: [Keyed] {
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
        #if PERK_MAP
        case "Map": MapWidget(w: w)
        #endif
        case "Preference": EmptyView()
        case "FilePicker": PickerWidget(w: w)
        #if PERK_DOWNLOAD
        case "Download": DownloadWidget(w: w).id(w.id)
        #endif
        #if PERK_STORE
        case "Purchase", "RestorePurchases": PurchaseWidget(w: w)
        #endif
        case "Text": TextWidget(w: w)
        case "Button": ButtonWidget(w: w)
        case "TextField", "SearchField": FieldWidget(w: w)
        case "Image": ImageWidget(w: w)
        #if PERK_PLAYBACK
        case "Video", "Audio": PlaybackWidget(w: w)
        #endif
        #if PERK_PHOTO
        case "Camera", "PhotoPicker": PhotoWidget(w: w)
        #endif
        case "Toggle", "Checkbox", "Picker", "SegmentedControl", "RadioGroup",
             "Slider", "Stepper", "DatePicker", "TimePicker": InputWidget(w: w)
        case "Alert", "Confirm", "Dialog", "Sheet", "Toast", "Snackbar": PresentationWidget(w: w)
        case "Chart": ChartWidget(w: w)
        case "Canvas": CanvasWidget(w: w)
        case "RichText": RichTextWidget(w: w)
        case "Progress", "Spinner", "Menu", "Icon", "Avatar", "Badge", "SwipeAction",
             "Section", "Disclosure", "Pager", "Carousel", "Toolbar", "ToolbarItem", "Overlay",
             "Spacer", "Divider", "Grid": SupportWidget(w: w)
        case "SplitView": SplitWidget(w: w)
        case "Row": RowWidget(w: w)
        case "NativeView": NativeHost(w: w).id(w.id)
        case "List": ListWidget(w: w).equatable()
        case "Scroll": ScrollWidget(w: w)
        #if PERK_WEB
        case "WebView": WebSurface(w: w)
        #endif
        default: Line(w: w, vertical: true)
        }
    }
}

/// The text a widget holds, joined. `<Text>` takes text only.
func text(of w: ResolvedWidget) -> String {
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
    #if canImport(UIKit)
    @Environment(\.horizontalSizeClass) private var width
    private var compact: Bool { session.compactRow(sizeClassCompact: width == .compact) }
    #else
    private var compact: Bool { session.compact }
    #endif
    @Environment(\.dynamicTypeSize) private var size
    private var vertical: Bool {
        w.stacks(compact: compact, largeText: size.isAccessibilitySize)
    }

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
                    Line(w: w, vertical: vertical)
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
            #if os(macOS)
            .modifier(DesktopAction { app.open(href, from: session) })
            #endif
            .layoutValue(key: GrowKey.self, value: Style(w).grow)
        } else {
            Line(w: w, vertical: vertical)
        }
    }
}

struct TextWidget: View {
    let w: ResolvedWidget

    @Environment(ScreenSession.self) private var session
    @Environment(\.locale) private var environmentLocale
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var locale: Locale { w.attr("locale").map(Locale.init(identifier:)) ?? environmentLocale }

    private func formatted() -> String {
        let raw = text(of: w)
        let fallback = w.attr("message").map { session.message($0, raw, locale: locale) } ?? raw
        if w.attr("format") == "instant" {
            return formatInstant(w.attr("value") ?? "", abbreviated: w.has("abbreviated"), zone: w.has("zone"), locale: locale) ?? fallback
        }
        guard let n = Double(w.attr("value") ?? ""), n.isFinite else { return fallback }
        let f = NumberFormatter()
        f.locale = locale
        f.numberStyle = .decimal
        switch w.attr("format") {
        case "date":
            let d = DateFormatter()
            d.locale = locale
            d.dateStyle = .medium
            return d.string(from: Date(timeIntervalSince1970: n / 1000))
        case "relative":
            return RelativeDateTimeFormatter().localizedString(for: date(from: n), relativeTo: Date())
        case "stamp":
            return formatStamp(date(from: n), mode: w.attr("mode") ?? "compact", locale: locale)
        case "plural":
            let form = plural(abs(n), locale.language.languageCode?.identifier ?? "")
            return (w.attr(form) ?? w.attr("other") ?? fallback)
                .replacingOccurrences(of: "#", with: f.string(from: NSNumber(value: n)) ?? String(n))
        case "currency": f.numberStyle = .currency; f.currencyCode = w.attr("currency")
        case "number": break
        default: return fallback
        }
        return f.string(from: NSNumber(value: n)) ?? fallback
    }

    private func date(from n: Double) -> Date {
        Date(timeIntervalSince1970: n > 100_000_000_000 ? n / 1000 : n)
    }

    private func formatInstant(_ value: String, abbreviated: Bool, zone: Bool, locale: Locale) -> String? {
        let formatter = ISO8601DateFormatter()
        let instant = formatter.date(from: value) ?? {
            formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
            return formatter.date(from: value)
        }()
        guard let instant else { return nil }
        let local = DateFormatter()
        local.locale = locale
        local.dateStyle = abbreviated ? .medium : .long
        local.timeStyle = .short
        let text = local.string(from: instant)
        return zone ? text + " " + (TimeZone.current.abbreviation(for: instant) ?? TimeZone.current.identifier) : text
    }

    private func formatStamp(_ date: Date, mode: String, locale: Locale) -> String {
        if mode == "notification" {
            let relative = RelativeDateTimeFormatter()
            relative.locale = locale
            relative.unitsStyle = .abbreviated
            return relative.localizedString(for: date, relativeTo: Date())
        }
        let today = Calendar.current.isDateInToday(date)
        let stamp = DateFormatter()
        stamp.locale = locale
        stamp.dateStyle = today ? .none : .medium
        stamp.timeStyle = today || mode == "detail" ? .short : .none
        if !today && mode != "detail" { stamp.timeStyle = .none }
        return stamp.string(from: date)
    }

    private func plural(_ n: Double, _ language: String) -> String {
        guard n.rounded() == n else { return "other" }
        let two = Int(n.truncatingRemainder(dividingBy: 100)), one = two % 10
        switch language {
        case "ar":
            if n == 0 { return "zero" }
            if n == 1 { return "one" }
            if n == 2 { return "two" }
            if (3...10).contains(two) { return "few" }
            return two >= 11 ? "many" : "other"
        case "ru", "uk", "pl":
            if language == "pl" ? n == 1 : one == 1 && two != 11 { return "one" }
            return (2...4).contains(one) && !(12...14).contains(two) ? "few" : "many"
        case "fr": return n <= 1 ? "one" : "other"
        case "zh", "ja", "ko", "vi", "th", "id": return "other"
        default: return n == 1 ? "one" : "other"
        }
    }

    private func rendered(_ value: String) -> Text {
        guard w.attr("format") == "rich" else { return Text(verbatim: value) }
        var rich = AttributedString()
        var start = value.startIndex
        for match in value.matches(of: #/\*\*([^*\n]+)\*\*|\*([^*\n]+)\*/#) {
            rich += AttributedString(value[start..<match.range.lowerBound])
            var span = AttributedString(String(match.1 ?? match.2 ?? ""))
            span.inlinePresentationIntent = match.1 != nil ? .stronglyEmphasized : .emphasized
            rich += span
            start = match.range.upperBound
        }
        rich += AttributedString(value[start...])
        return Text(rich)
    }

    @ViewBuilder private func label(_ value: String) -> some View {
        if w.has("selectable") { rendered(value).textSelection(.enabled) }
        else { rendered(value) }
    }

    var body: some View {
        let style = Style(w)
        let value = formatted()
        Group {
            if w.handles("tap") {
                label(value).onTapGesture { session.send(id: w.id, event: "tap") }
                    .accessibilityAddTraits(.isButton)
            } else { label(value) }
        }
        .modifier(LongPressAction(w: w))
        .multilineTextAlignment(alignment(style))
        .modifier(Styled(style: style))
        .animation(w.has("animate") && !reduceMotion ? .default : nil, value: value)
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
    @State private var confirming = false
    @Environment(\.perkTheme) private var theme
    let w: ResolvedWidget
    @Environment(ScreenSession.self) private var session
    @Environment(AppModel.self) private var app
    @Environment(\.flexParent) private var parent

    var body: some View {
        let style = Style(w)
        let posts = w.has("action") || w.has("command")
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
        .confirmationDialog("Discard unsaved changes?", isPresented: $confirming, titleVisibility: .visible) {
            Button("Discard and leave", role: .destructive) {
                if let href = w.attr("href") { app.open(href, from: session) }
            }
            Button("Stay", role: .cancel) {}
        }
        .modifier(LongPressAction(w: w))
        #if os(macOS)
        .modifier(DesktopAction(perform: press))
        #endif
        .modifier(RestoreFocus(id: w.id))
        .modifier(ButtonLook(background: style.word("background"), color: theme.color(style.word("color")) ?? style.color, radius: style.number("radius")))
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

    @Environment(ControlFocus.self) private var focus

    private func press() {
        focus.last = w.id
        if w.handles("click") {
            session.send(id: w.id, event: "click")
        } else if let href = w.attr("href") {
            if w.has("confirmLeave") { confirming = true }
            else { app.open(href, from: session) }
        } else if let id = w.attr("profile") {
            app.selectProfile(id.isEmpty ? nil : id, from: session)
        } else if let source = w.attr("refresh") {
            session.refresh(source: source)
        } else if w.has("command") {
            Task { await session.submit(w) }
        } else if let source = w.attr("more") {
            session.more(source)
        } else if let action = w.attr("action") {
            let fields = w.fields ?? []
            Task { await app.post(action: action, fields: fields, from: session, reset: w.attr("reset")) }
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
    @Environment(\.perkTheme) private var theme
    let background: String?
    let color: Color?
    let radius: CGFloat?

    func body(content: Content) -> some View {
        let shape: ButtonBorderShape = radius.map { .roundedRectangle(radius: $0) } ?? .automatic
        switch background {
        case "none":
            content.buttonStyle(.borderless).tint(color ?? theme.color("accent"))
        case "accent":
            content.buttonStyle(.borderedProminent).buttonBorderShape(shape).foregroundIfSet(color)
        case "danger":
            content.buttonStyle(.borderedProminent).buttonBorderShape(shape).tint(theme.color("danger") ?? .red).foregroundIfSet(color)
        case "success":
            content.buttonStyle(.borderedProminent).buttonBorderShape(shape).tint(theme.color("success") ?? .green).foregroundIfSet(color)
        default:
            content.buttonStyle(.bordered).buttonBorderShape(shape).tint(color ?? theme.color("accent"))
        }
    }
}

// SwiftUI can deliver the previous keystroke's screen update and a newer
// edit in the same frame. Reconcile them once, before changing either side.
struct FieldValues: Equatable {
    let screen: String
    let draft: String

    enum Change: Equatable {
        case none, input(String), replace(String)
    }

    static func == (lhs: Self, rhs: Self) -> Bool {
        sameText(lhs.screen, rhs.screen) && sameText(lhs.draft, rhs.draft)
    }

    func change(from old: Self) -> Change {
        if sameText(screen, draft) { return .none }
        if !sameText(old.draft, draft) { return .input(draft) }
        return .replace(screen)
    }
}

struct FieldWidget: View {
    let w: ResolvedWidget
    @Environment(ScreenSession.self) private var session
    @State private var text = ""

    var body: some View {
        let value = w.attr("value") ?? ""
        let error = w.attr("error") ?? ""
        field
            .accessibilityHint(error)
            .modifier(RestoreFocus(id: w.id, requested: w.has("focus")) { active in
                if w.handles("focus") { session.send(id: w.id, event: "focus", value: String(active)) }
            })
            .textFieldStyle(.roundedBorder)
            .disabled(w.has("disabled") || w.has("readonly"))
            .submitLabel(w.widget == "SearchField" ? .search : .return)
            .onSubmit { session.send(id: w.id, event: "submit") }
            .labelIfSet(w.attr("label") ?? w.attr("placeholder"))
            .modifier(Styled(style: Style(w)))
            .onAppear { text = value }
            .onChange(of: FieldValues(screen: value, draft: text)) { old, now in
                switch now.change(from: old) {
                case .input(let edited):
                    if w.handles("input") { session.send(id: w.id, event: "input", value: edited) }
                case .replace(let updated): text = updated
                case .none: break
                }
            }
        if !error.isEmpty { Text(error).font(.footnote).foregroundStyle(.red) }
    }

    @ViewBuilder
    private var field: some View {
        let placeholder = w.attr("placeholder") ?? ""
        if w.widget == "SearchField" {
            HStack {
                Image(systemName: "magnifyingglass").accessibilityHidden(true)
                TextField(placeholder, text: $text)
                    #if canImport(UIKit)
                    .textInputAutocapitalization(.never)
                    #endif
                    .autocorrectionDisabled()
                if !text.isEmpty {
                    Button("Clear", systemImage: "xmark.circle.fill") { text = "" }
                        .labelStyle(.iconOnly)
                }
            }
        } else if w.has("multiline") {
            TextField(placeholder, text: $text, axis: .vertical)
                .lineLimit(min(20, max(2, Int(w.attr("rows") ?? "") ?? 4)), reservesSpace: true)
        } else {
            singleLine(placeholder)
        }
    }

    @ViewBuilder
    private func singleLine(_ placeholder: String) -> some View {
        switch w.attr("kind") {
        case "password":
            SecureField(placeholder, text: $text)
                .textContentType(.password)
        #if canImport(UIKit)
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
        #endif
        default:
            TextField(placeholder, text: $text)
        }
    }
}

private struct StagedImage: View {
    let handle: String
    @Environment(ScreenSession.self) private var session
    @State private var thumbnail: CGImage?

    var body: some View {
        Group {
            if let thumbnail {
                Image(decorative: thumbnail, scale: 1).resizable().scaledToFit()
            } else { Image(systemName: "photo").foregroundStyle(.tertiary) }
        }
        .privacySensitive()
        .task(id: handle) {
            thumbnail = nil
            guard let data = session.staged(handle) else { return }
            let image = await Task.detached(priority: .utility) { () -> CGImage? in
                guard let src = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
                let options: [CFString: Any] = [
                    kCGImageSourceCreateThumbnailFromImageAlways: true,
                    kCGImageSourceCreateThumbnailWithTransform: true,
                    kCGImageSourceThumbnailMaxPixelSize: 1024
                ]
                return CGImageSourceCreateThumbnailAtIndex(src, 0, options as CFDictionary)
            }.value
            if !Task.isCancelled { thumbnail = image }
        }
    }
}

private struct AttachmentImage: View {
    let name: String
    let handle: String
    @Environment(ScreenSession.self) private var session
    @State private var thumbnail: CGImage?

    var body: some View {
        Group {
            if let thumbnail {
                Image(decorative: thumbnail, scale: 1).resizable().scaledToFit()
            } else { Image(systemName: "photo").foregroundStyle(.tertiary) }
        }
        .privacySensitive()
        .task(id: [name, handle]) {
            thumbnail = nil
            guard let data = await session.attachment(name, id: handle) else { return }
            let image = await Task.detached(priority: .utility) { () -> CGImage? in
                guard let src = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
                let options: [CFString: Any] = [
                    kCGImageSourceCreateThumbnailFromImageAlways: true,
                    kCGImageSourceCreateThumbnailWithTransform: true,
                    kCGImageSourceThumbnailMaxPixelSize: 1024
                ]
                return CGImageSourceCreateThumbnailAtIndex(src, 0, options as CFDictionary)
            }.value
            if !Task.isCancelled { thumbnail = image }
        }
    }
}

struct ImageWidget: View {
    let w: ResolvedWidget
    @Environment(AppModel.self) private var app
    @Environment(ScreenSession.self) private var session

    var body: some View {
        if w.has("zoom") {
            ZoomImage(w: w)
        } else {
            picture
        }
    }

    private var picture: some View {
        let style = Style(w)
        let alt = w.attr("alt") ?? ""
        return Group {
            if let collection = w.attr("collection") {
                AttachmentImage(name: collection, handle: w.attr("src") ?? "")
            } else if session.staged(w.attr("src") ?? "") != nil {
                StagedImage(handle: w.attr("src") ?? "")
            } else {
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

private struct RowFrames: PreferenceKey {
    static let defaultValue: [String: CGRect] = [:]
    static func reduce(value: inout [String: CGRect], nextValue: () -> [String: CGRect]) {
        value.merge(nextValue(), uniquingKeysWith: { _, last in last })
    }
}

// Read the observed node inside the row, never while enumerating the List.
private struct LiveRow: View {
    let row: ResolvedRow
    var body: some View { NodeView(node: row.node) }
}

struct ListWidget: View, Equatable {
    // A structural pass always allocates new slots. For a point edit SwiftUI
    // can skip the ForEach entirely and invalidate only the observing LiveRow.
    nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        guard let first = lhs.w.listRows?.first, first === rhs.w.listRows?.first else { return false }
        return lhs.w.style == rhs.w.style && lhs.w.attrs == rhs.w.attrs
    }

    let w: ResolvedWidget
    @Environment(ScreenSession.self) private var session

    @ViewBuilder private var rows: some View {
        if let slots = w.listRows {
            ForEach(slots) { row in
                framed(LiveRow(row: row), id: row.id)
            }
        } else {
            ForEach(Nodes(nodes: w.children).keyed) { item in
                framed(NodeView(node: item.node), id: item.id)
            }
        }
    }

    private func framed(_ view: some View, id: String) -> some View {
        view.environment(\.flexParent, FlexParent(vertical: true, stretch: true))
            .environment(\.inList, true)
            #if !os(macOS)
            .background(GeometryReader { row in
                Color.clear.preference(key: RowFrames.self,
                    value: [id: row.frame(in: .named(w.id))])
            })
            #endif
    }

    @ViewBuilder private var list: some View {
        #if os(macOS)
        // A macOS List is a single Tab stop. Mount every row so Tab can
        // reach individual controls even when they start off screen.
        ScrollView {
            VStack(alignment: .leading, spacing: 8) { rows }
                .padding(6)
        }
        .accessibilityElement(children: .contain)
        #else
        GeometryReader { viewport in
            ScrollViewReader { proxy in
                List { rows }
                .coordinateSpace(name: w.id)
                .scrollContentBackground(.hidden)
                .scrollDismissesKeyboard(.interactively)
                .onAppear {
                    guard let saved = session.listPositions[w.id] else { return }
                    let space = viewport.size.height - saved.height
                    let y = abs(space) < 1 ? 0 : saved.offset / space
                    proxy.scrollTo(saved.key, anchor: UnitPoint(x: 0.5, y: y))
                }
                .onPreferenceChange(RowFrames.self) { frames in
                    let visible = frames.filter { $0.value.maxY > 0 && $0.value.minY < viewport.size.height }
                    if let row = visible.min(by: { $0.value.minY < $1.value.minY }) {
                        session.listPositions[w.id] = (row.key, Double(row.value.minY), Double(row.value.height))
                        if w.handles("visible") { session.send(id: w.id, event: "visible", value: row.key) }
                    }
                }
                .onChange(of: w.attr("scroll") ?? "") { _, key in
                    if !key.isEmpty { proxy.scrollTo(key, anchor: .center) }
                }
            }
        }
        #endif
    }

    var body: some View {
        list
            .refreshable { await session.refresh() }
            .modifier(Styled(style: Style(w), growsByDefault: true))
    }
}

struct ScrollWidget: View {
    let w: ResolvedWidget
    @Environment(ScreenSession.self) private var session

    var body: some View {
        let style = Style(w)
        let align = style.word("align") ?? "stretch"
        let vertical = !w.has("horizontal")
        ScrollViewReader { proxy in
            ScrollView(vertical ? .vertical : .horizontal) {
                Flex(vertical: vertical, gap: style.gap, align: align, justify: "start", fillWidth: vertical) {
                    Nodes(nodes: w.children)
                        .environment(\.flexParent, FlexParent(vertical: vertical, stretch: align == "stretch"))
                }
                .padding(style.padding)
                .id("scroll-end")
                .background(GeometryReader { content in
                    Color.clear.preference(key: ScrollEndKey.self, value: content.frame(in: .named(w.id)))
                })
            }
            .coordinateSpace(name: w.id)
            .scrollDismissesKeyboard(.interactively)
            .onPreferenceChange(ScrollEndKey.self) { frame in
                let atEnd = vertical ? frame.maxY <= (style.number("height") ?? 800) + 8 : frame.maxX <= 800
                if w.handles("end") { session.send(id: w.id, event: "end", value: atEnd ? "true" : "false") }
                if w.handles("visible") { session.send(id: w.id, event: "visible", value: atEnd ? "end" : "") }
            }
            .onChange(of: w.attr("scroll") ?? "") { _, key in
                if key == "end" || key.hasPrefix("end:") { proxy.scrollTo("scroll-end", anchor: .bottom) }
                else if !key.isEmpty { proxy.scrollTo(key, anchor: .bottom) }
            }
            // Padding sits inside the scrolling area, and `align` places the children.
            .modifier(Styled(style: style.without("padding", "align"), growsByDefault: vertical))
        }
    }
}

private struct ScrollEndKey: PreferenceKey {
    static var defaultValue: CGRect = .zero
    static func reduce(value: inout CGRect, nextValue: () -> CGRect) { value = nextValue() }
}

struct PickerWidget: View {
    let w: ResolvedWidget
    @Environment(ScreenSession.self) private var session
    @Environment(AppModel.self) private var app
    @State private var presenting = false
    @State private var reading = false
    @State private var upload = UploadState()
    @State private var transfer: Task<Void, Never>?
    @State private var transferID: UUID?

    var body: some View {
        let imageOnly = w.attr("accept") == "image/*"
        HStack {
            Button(w.attr("label") ?? "Choose file") { presenting = true }
            if upload.file != nil && upload.status != "uploading" {
                Button("Retry") {
                    upload.retry()
                    submit()
                }
            }
            if reading || upload.status == "uploading" { ProgressView().accessibilityLabel("Uploading") }
        }
        .disabled(reading || session.posting || transfer != nil)
        .modifier(Styled(style: Style(w)))
        .onDisappear { transfer?.cancel(); transferID = nil; transfer = nil }
        .fileImporter(isPresented: $presenting, allowedContentTypes: [imageOnly ? .image : .data],
                      allowsMultipleSelection: false) { result in
            guard case .success(let files) = result, let url = files.first else {
                upload.finish(success: false)
                report()
                return
            }
            if w.has("stream") {
                stream(url, imageOnly: imageOnly)
                return
            }
            let limit = min(16777216, max(1, Int(w.attr("maxBytes") ?? "") ?? 1048576))
            let name = w.attr("name") ?? "file"
            reading = true
            Task {
                defer { reading = false }
                do {
                    let file = try await Self.read(url, name: name, limit: limit, imageOnly: imageOnly)
                    upload.pick(file, maxBytes: limit)
                    submit()
                } catch {
                    upload.finish(success: false)
                    report()
                }
            }
        } onCancellation: {
            upload.cancel()
            report()
        }
        if transfer != nil { Button("Cancel upload") { transfer?.cancel() } }
    }

    private func stream(_ url: URL, imageOnly: Bool) {
        guard app.stack.last === session, transfer == nil else { return }
        let id = UUID()
        transferID = id
        session.send(id: w.id, event: "status", value: "uploading")
        transfer = Task {
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            var status = "failed"
            do {
                let info = try url.resourceValues(forKeys: [.contentTypeKey, .isRegularFileKey])
                if info.isRegularFile == true && (!imageOnly || info.contentType?.conforms(to: .image) == true) {
                    status = try await app.client.streamUpload(w, source: url,
                        mime: info.contentType?.preferredMIMEType ?? "application/octet-stream") { value in
                        if transferID == id && app.stack.last === session {
                            session.send(id: w.id, event: "progress", value: String(value))
                        }
                    }
                }
            } catch { status = "failed" }
            guard transferID == id else { return }
            transfer = nil
            transferID = nil
            if app.stack.last === session {
                session.send(id: w.id, event: "status", value: Task.isCancelled ? "cancelled" : status)
            }
        }
    }

    private func report() {
        session.send(id: w.id, event: "status", value: !w.has("action") && upload.status == "uploaded" ? "saved" : upload.status)
    }

    private func submit() {
        report()
        guard let file = upload.file else { return }
        Task {
            let ok: Bool
            if let action = w.attr("action") {
                ok = await app.post(action: action, fields: w.fields ?? [], from: session, upload: file)
            } else if w.has("collection") {
                ok = await session.capture(file,for:w)
            } else if let id = session.stage(file, replacing: w.attr("file")) {
                session.send(id: w.id, event: "file", value: id)
                ok = true
            } else { ok = false }
            upload.finish(success: ok)
            report()
        }
    }

    private nonisolated static func read(_ url: URL, name: String, limit: Int, imageOnly: Bool) async throws -> Upload {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let metadata = try url.resourceValues(forKeys: [.contentTypeKey, .isRegularFileKey])
        guard metadata.isRegularFile == true, !imageOnly || metadata.contentType?.conforms(to: .image) == true else {
            throw CocoaError(.fileReadUnsupportedScheme)
        }
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        var bytes = Data()
        while bytes.count <= limit, let chunk = try handle.read(upToCount: min(65536, limit + 1 - bytes.count)), !chunk.isEmpty {
            bytes.append(chunk)
        }
        return Upload(name: name, filename: url.lastPathComponent, mime: metadata.contentType?.preferredMIMEType ?? "application/octet-stream", data: bytes)
    }
}
#endif
