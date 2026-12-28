#if canImport(UIKit) || os(macOS)
import PerkCore
import SwiftUI

/// Key focus by the compiler's stable row identity. A removed trigger no
/// longer observes requests and cannot focus a different row by index.
@Observable final class ControlFocus {
    var last: String?
    var request: String?
    var revision = 0

    func restore(_ id: String?) {
        request = id
        revision &+= 1
    }
}

struct RestoreFocus: ViewModifier {
    let id: String
    var requested: Bool = false
    var changed: ((Bool) -> Void)? = nil
    @Environment(ControlFocus.self) private var focus
    @FocusState private var keyboard: Bool
    @AccessibilityFocusState private var accessible: Bool

    func body(content: Content) -> some View {
        content.focused($keyboard).accessibilityFocused($accessible)
            .onChange(of: requested, initial: true) { _, active in
                if active { keyboard = true; accessible = true }
            }
            .onChange(of: keyboard) { _, active in
                if active { focus.last = id }
                changed?(active)
            }
            .onChange(of: accessible) { _, active in if active { focus.last = id } }
            .onChange(of: focus.revision) { _, _ in
                if focus.request == id {
                    keyboard = true
                    accessible = true
                }
            }
    }
}

struct LongPressAction: ViewModifier {
    let w: ResolvedWidget
    @Environment(ScreenSession.self) private var session

    func body(content: Content) -> some View {
        if w.handles("longpress") {
            content.highPriorityGesture(LongPressGesture().onEnded { _ in send() })
                .accessibilityAction(named: "More actions") { send() }
        } else {
            content
        }
    }

    private func send() { session.send(id: w.id, event: "longpress") }
}

struct InputWidget: View {
    let w: ResolvedWidget
    @Environment(ScreenSession.self) private var session
    @Environment(AppModel.self) private var app
    @Environment(\.dynamicTypeSize) private var size

    private var label: String { w.attr("label") ?? "" }
    private var value: String { w.attr("value") ?? "" }

    var body: some View {
        control
            .modifier(RestoreFocus(id: w.id))
            .disabled(w.has("disabled") || w.has("readonly") || (w.has("action") && session.posting))
            .modifier(Styled(style: Style(w)))
    }

    private func input(_ text: String) {
        if let action = w.attr("action") {
            Task { await app.post(action: action, fields: w.fields ?? [], from: session) }
        } else {
            session.send(id: w.id, event: "input", value: text)
        }
    }

    @ViewBuilder private var control: some View {
        switch w.widget {
        case "Toggle":
            Toggle(label, isOn: Binding(get: { w.has("value") }, set: { input(String($0)) }))
        case "Checkbox":
            #if os(macOS)
            Toggle(label, isOn: Binding(get: { w.has("value") }, set: { input(String($0)) }))
                .toggleStyle(.checkbox)
                .modifier(DesktopAction { input(String(!w.has("value"))) })
                .labelsHidden()
                .accessibilityLabel(label)
            #else
            Button { input(String(!w.has("value"))) } label: {
                Label(label, systemImage: w.has("value") ? "checkmark.square.fill" : "square")
                    .frame(minHeight: 44)
            }
            .buttonStyle(.borderless)
            .accessibilityValue(w.has("value") ? "Checked" : "Unchecked")
            #endif
        case "Picker", "SegmentedControl", "RadioGroup":
            choices
        case "Stepper", "Slider":
            numeric
        default:
            calendar
        }
    }

    @ViewBuilder private var choices: some View {
        let items = w.attrs["options"]?.array?.compactMap(\.string) ?? []
        let names = w.attrs["labels"]?.array?.compactMap(\.string) ?? []
        let labels = names.count == items.count ? names : items
        let selected = items.firstIndex { sameText($0, value) } ?? -1
        if w.widget == "RadioGroup" {
            VStack(alignment: .leading) {
                Text(label).accessibilityAddTraits(.isHeader)
                ForEach(items.indices, id: \.self) { i in
                    Button { input(items[i]) } label: {
                        Label(labels[i], systemImage: i == selected ? "largecircle.fill.circle" : "circle")
                            .frame(minHeight: 44)
                    }
                    .buttonStyle(.borderless)
                    .accessibilityAddTraits(i == selected ? .isSelected : [])
                }
            }
        } else {
            let selection = Binding(get: { selected }, set: { if items.indices.contains($0) { input(items[$0]) } })
            let picker = Picker(label, selection: selection) {
                if selected == -1 { Text("Choose").tag(-1) }
                ForEach(items.indices, id: \.self) { i in Text(labels[i]).tag(i) }
            }
            if w.widget == "SegmentedControl" && !size.isAccessibilitySize {
                picker.pickerStyle(.segmented)
            } else {
                picker.pickerStyle(.menu)
            }
        }
    }

    @ViewBuilder private var numeric: some View {
        let low = Double(w.attr("min") ?? "") ?? 0
        let high = Double(w.attr("max") ?? "") ?? 100
        let step = Double(w.attr("step") ?? "") ?? 1
        if low.isFinite, high.isFinite, low < high, step > 0, step.isFinite,
           ((high - low) / step).isFinite, step <= high - low {
            let current = min(high, max(low, Double(value) ?? low))
            let selection = Binding(get: { current }, set: { input(String($0)) })
            if w.widget == "Slider" {
                Slider(value: selection, in: low...high, step: step) { editing in
                    if !editing { session.send(id: w.id, event: "commit", value: String(current)) }
                } label: { Text(label) }
                    .accessibilityValue(current.formatted())
            } else {
                Stepper(value: selection, in: low...high, step: step) {
                    Text("\(label) \(current.formatted())")
                }
            }
        } else {
            Text(label).accessibilityHint("Invalid range")
        }
    }

    private var calendar: some View {
        let day = w.widget == "DatePicker"
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.calendar = Calendar(identifier: .gregorian)
        formatter.timeZone = TimeZone(secondsFromGMT: 0)
        formatter.dateFormat = day ? "yyyy-MM-dd" : "HH:mm"
        let binding = Binding(get: { formatter.date(from: value) ?? Date() },
                              set: { input(formatter.string(from: $0)) })
        return DatePicker(label, selection: binding, displayedComponents: day ? .date : .hourAndMinute)
            .environment(\.timeZone, formatter.timeZone)
            .environment(\.calendar, formatter.calendar)
    }
}

struct PresentationWidget: View {
    let w: ResolvedWidget
    @Environment(ScreenSession.self) private var session

    @Environment(ControlFocus.self) private var focus
    @State private var confirmClose = false
    @State private var trigger: String?
    @State private var complete: (@MainActor () -> Void)?
    private var title: String { w.attr("title") ?? "" }
    private var message: String { w.attr("message") ?? "" }
    private var open: Binding<Bool> {
        Binding(get: { w.has("open") }, set: { if !$0 { close() } })
    }

    @ViewBuilder var body: some View {
        switch w.widget {
        case "Toast", "Snackbar":
            if w.has("open") {
                HStack {
                    Text(message)
                    Button("Dismiss") { close() }
                }
                .padding().background(.regularMaterial, in: .rect(cornerRadius: 12))
                .task(id: message) {
                    #if os(macOS)
                    AccessibilityNotification.Announcement(message).post()
                    let duration = NSWorkspace.shared.isVoiceOverEnabled ? 8 : 3
                    #else
                    UIAccessibility.post(notification: .announcement, argument: message)
                    let duration = UIAccessibility.isVoiceOverRunning ? 8 : 3
                    #endif
                    do { try await Task.sleep(for: .seconds(duration)) }
                    catch { return }
                    close()
                }
            }
        case "Sheet", "Dialog":
            anchor.sheet(isPresented: open, onDismiss: {
                focus.restore(trigger)
                complete?()
                complete = nil
            }) {
                NavigationStack {
                    ScrollView { VStack { Nodes(nodes: w.children) }.padding() }
                        .navigationTitle(title)
                        .toolbar {
                            ToolbarItem(placement: .cancellationAction) {
                                Button(session.message("close", "Close")) {
                                    if w.has("confirmLeave") { confirmClose = true } else { close() }
                                }
                            }
                        }
                }
                .interactiveDismissDisabled(w.has("confirmLeave"))
                .confirmationDialog(session.message("discard", "Discard unsaved changes?"), isPresented: $confirmClose, titleVisibility: .visible) {
                    Button(session.message("leave", "Discard and leave"), role: .destructive) { close() }
                    Button(session.message("stay", "Stay"), role: .cancel) {}
                }
                .onAppear { complete = session.dismissal(w.id) }
                .onDisappear { if !w.has("open") { complete?() } }
                .presentationDetents(w.widget == "Dialog" ? [.medium, .large] : [.large])
            }
        default:
            anchor.alert(title, isPresented: open) {
                if w.widget == "Confirm" {
                    Button("Cancel", role: .cancel) { session.send(id: w.id, event: "cancel") }
                }
                Button("OK") { session.send(id: w.id, event: "confirm") }
            } message: { Text(message) }
            .onChange(of: w.has("open")) { _, shown in
                if !shown { focus.restore(trigger) }
            }
        }
    }

    private var anchor: some View {
        Color.clear.frame(height: 0).onChange(of: w.has("open"), initial: true) { _, shown in
            if shown { trigger = focus.last }
        }
    }

    private func close() { session.send(id: w.id, event: "input", value: "false") }
}

/// Both panes share the screen session, including when only one is visible.
struct SplitWidget: View {
    let w: ResolvedWidget
    @Environment(ScreenSession.self) private var session
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        let style = Style(w)
        let wide = !session.compact && !size.isAccessibilitySize
        let detail = w.has("open")
        Group {
            if w.children.count == 2 {
                if wide {
                    HStack(alignment: .top, spacing: style.gap) {
                        NodeView(node: w.children[0]).frame(maxWidth: 320)
                        NodeView(node: w.children[1]).frame(maxWidth: .infinity)
                    }
                } else {
                    NodeView(node: w.children[detail ? 1 : 0])
                        .id(detail)
                        .transition(.push(from: detail ? .trailing : .leading))
                }
            }
        }
        .modifier(Styled(style: style, growsByDefault: true))
    }
}

struct SupportWidget: View {
    let w: ResolvedWidget
    @Environment(ScreenSession.self) private var session
    @Environment(\.dynamicTypeSize) private var size
    @Environment(\.inList) private var inList

    private var label: String { w.attr("label") ?? "" }
    private var children: Nodes { Nodes(nodes: w.children) }
    private var style: Style { Style(w) }
    private var columns: [GridItem] {
        if !size.isAccessibilitySize, let minimum = Double(w.attr("minColumnWidth") ?? ""),
           minimum.isFinite, minimum > 0 {
            return [GridItem(.adaptive(minimum: max(1, minimum)), spacing: style.gap)]
        }
        let count = size.isAccessibilitySize ? 1 : min(64, max(1, Int(w.attr("columns") ?? "") ?? 2))
        return Array(repeating: GridItem(.flexible(), spacing: style.gap), count: count)
    }

    private var icon: String {
        let name = w.attr("name") ?? ""
        return ["heart":"heart", "check":"checkmark", "search":"magnifyingglass", "settings":"gearshape",
                "home":"house", "info":"info.circle"][name] ?? name
    }

    @ViewBuilder var body: some View {
        switch w.widget {
        case "Toolbar":
            Color.clear.frame(height: 0).toolbar {
                #if os(macOS)
                ToolbarItemGroup(placement: .primaryAction) { children }
                #else
                ToolbarItemGroup(placement: .topBarTrailing) { children }
                #endif
            }
        case "ToolbarItem": children
        case "Spacer":
            Spacer(minLength: 0).layoutValue(key: GrowKey.self, value: max(1, style.grow))
        case "Avatar":
            ImageWidget(w: w).frame(width: style.number("width") ?? 44, height: style.number("height") ?? 44).clipShape(Circle())
        case "SwipeAction":
            #if os(macOS)
            HStack {
                children
                Button(label, action: press).modifier(DesktopAction(perform: press))
            }
            #else
            if inList {
                children.swipeActions { Button(label, action: press) }
                    .accessibilityAction(named: Text(label), press)
            } else {
                HStack { children; Button(label, action: press) }
            }
            #endif
        default:
            content.modifier(Styled(style: style))
        }
    }

    private func press() { session.send(id: w.id, event: "click") }

    @ViewBuilder private var content: some View {
        switch w.widget {
        case "Grid":
            LazyVGrid(columns: columns, spacing: style.gap) {
                children
            }
        case "Overlay": ZStack { children }
        case "Divider": Divider()
        case "Progress":
            ProgressView(label, value: min(1, max(0, Double(w.attr("value") ?? "") ?? 0)))
        case "Spinner": ProgressView(label)
        case "Menu": Menu(label) { children }
        case "Icon":
            Image(systemName: icon).accessibilityHidden(label.isEmpty).accessibilityLabel(label)
        case "Badge":
            children.font(.caption).padding(.horizontal, 8).padding(.vertical, 3)
                .background(.quaternary, in: Capsule())
        case "Section":
            let title = w.attr("title") ?? ""
            if inList {
                Section(title) { children }
            } else {
                VStack(alignment: .leading, spacing: style.gap) {
                    Text(title).font(.headline).accessibilityAddTraits(.isHeader)
                    children
                }
            }
        case "Disclosure":
            DisclosureGroup(label, isExpanded: Binding(get: { w.has("open") },
                set: { session.send(id: w.id, event: "input", value: String($0)) })) { children }
        case "Pager":
            TabView { children }
                #if canImport(UIKit)
                .tabViewStyle(.page)
                .indexViewStyle(.page(backgroundDisplayMode: .always))
                #endif
                .frame(height: style.number("height") ?? (size.isAccessibilitySize ? 440 : 240))
        case "Carousel":
            ScrollView(.horizontal) {
                LazyHStack(spacing: style.gap) {
                    children.containerRelativeFrame(.horizontal, count: 6, span: 5, spacing: style.gap)
                }.scrollTargetLayout()
            }.scrollTargetBehavior(.viewAligned)
        default: EmptyView()
        }
    }
}
#endif
