#if canImport(UIKit) || os(macOS)
import PerkCore
import SwiftUI

/// One screen of the navigation stack.
struct ScreenView: View {
    let session: ScreenSession
    @State private var focus = ControlFocus()
    @Environment(\.dynamicTypeSize) private var size

    private var backPlacement: ToolbarItemPlacement {
        #if os(macOS)
        .navigation
        #else
        .topBarLeading
        #endif
    }

    private var openDetail: ResolvedWidget? {
        guard session.compact || size.isAccessibilitySize,
              case .widget(let root) = session.resolved.tree.first else { return nil }
        for case .widget(let child) in root.children where child.widget == "SplitView" && child.has("open") {
            return child
        }
        return nil
    }

    @ViewBuilder
    var body: some View {
        if let detail = openDetail {
            screen
                #if canImport(UIKit)
                .navigationBarBackButtonHidden(true)
                #endif
                .toolbar {
                    ToolbarItem(placement: backPlacement) {
                        Button("Back", systemImage: "chevron.backward") {
                            session.send(id: detail.id, event: "input", value: "false")
                        }
                    }
                }
        } else {
            screen
                #if PERK_WEB
                .modifier(GuardedBack(session: session))
                #endif
        }
    }

    #if os(macOS)
    @Environment(AppModel.self) private var app

    private var actions: DesktopActions {
        var back: (() -> Void)?
        if let detail = openDetail {
            back = { session.send(id: detail.id, event: "input", value: "false") }
        } else if app.stack.count > 1 {
            back = { app.pop(to: app.stack.count - 1) }
        }
        let canReload: Bool
        switch session.phase {
        case .ready, .failed: canReload = !session.posting
        default: canReload = false
        }
        return DesktopActions(back: back, reload: canReload ? { session.reload(resetState: false) } : nil)
    }
    #endif

    private func appearance(_ key: String) -> String? {
        if let attr = session.resolved.services.last(where: { $0.widget == "Appearance" && $0.has(key) })?.attr(key) { return attr }
        guard case .widget(let root) = session.resolved.tree.first else { return nil }
        return root.attr(key)
    }

    private var screen: some View {
        content
            .background {
                GeometryReader { proxy in
                    Color.clear.onChange(of: Int(proxy.size.width), initial: true) { _, width in
                        session.resize(width)
                    }
                }
            }
            .navigationTitle(session.title ?? "")
            #if os(iOS)
            .navigationBarTitleDisplayMode(appearance("titleMode") == "inline" ? .inline : .automatic)
            .toolbar(appearance("navigationBar") == "hidden" ? .hidden : .automatic, for: .navigationBar)
            .toolbar(appearance("tabBar") == "hidden" ? .hidden : .automatic, for: .tabBar)
            .toolbarBackground(["dark", "light"].contains(appearance("barScheme") ?? "") ? .visible : .automatic, for: .navigationBar, .tabBar)
            .toolbarColorScheme(appearance("barScheme") == "dark" ? .dark : appearance("barScheme") == "light" ? .light : nil, for: .navigationBar, .tabBar)
            #endif
            .environment(session)
            .environment(focus)
            #if os(macOS)
            .focusedSceneValue(\.desktopActions, actions)
            #endif
    }

    @ViewBuilder
    private var content: some View {
        switch session.phase {
        case .signedOut:
            ContentUnavailableView("Signed out", systemImage: "lock", description: Text("Sign in again to continue."))
        case .loading:
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .accessibilityLabel(session.message("loading", "Loading"))
        case .failed(let message):
            ContentUnavailableView {
                Label(session.message("error", "Something went wrong"), systemImage: "exclamationmark.triangle")
            } description: {
                Text(message)
            } actions: {
                Button(session.message("retry", "Retry")) { session.retry() }
                    .buttonStyle(.borderedProminent)
            }
        case .notFound:
            if session.resolved.tree.isEmpty {
                ContentUnavailableView("Not found", systemImage: "questionmark.circle", description: Text("This screen does not exist."))
            } else {
                ScreenBody(session: session)
            }
        case .ready:
            ScreenBody(session: session)
        }
    }
}

/// The `<Screen>` widget: a column that fills the screen.
///
/// A screen scrolls as a whole. One that holds a `<List>`, a `<Scroll>`,
/// or an `<Image zoom>` does not, because those need the room that is left.
struct ScreenBody: View {
    @Environment(AppModel.self) private var app
    @Environment(\.colorScheme) private var scheme
    @Environment(\.scenePhase) private var phase
    @ScaledMetric private var scale: CGFloat = 1
    let session: ScreenSession
    @State private var wasActive = false

    var body: some View {
        let screen = root
        let theme = PerkTheme(definition: screen?.attr("theme").flatMap { app.config.themes[$0] }, dark: scheme == .dark, scale: scale)
        let style = screen.map { Style($0) } ?? Style.none
        let align = style.word("align") ?? "stretch"
        let column = Flex(vertical: true, gap: style.gap, align: align, justify: style.word("justify") ?? "start", fillWidth: true, fillHeight: session.scrollsItself) {
            Nodes(nodes: screen?.children ?? session.resolved.tree)
                .environment(\.flexParent, FlexParent(vertical: true, stretch: align == "stretch"))
        }
        .modifier(TextStyle(style: style))
        .padding(style.padding)
        .frame(maxWidth: style.number("max-width"))
        .frame(maxWidth: .infinity)

        Group {
            if session.scrollsItself {
                column.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            } else if session.loadsData {
                ScrollView { column }
                    .scrollDismissesKeyboard(.interactively)
                    .refreshable { await session.refresh() }
            } else {
                ScrollView { column }
                    .scrollDismissesKeyboard(.interactively)
            }
        }
        .background((theme.color(style.word("background") ?? "surface") ?? style.background ?? Color.screenBackground(grouped: session.holdsList)).ignoresSafeArea())
        .environment(\.perkTheme, theme)
        .tint(theme.color("accent") ?? .accentColor)
        .fontIfSet(theme.font("body"))
        .foregroundStyle(theme.color("primary") ?? .primary)
        .onChange(of: active, initial: true) { _, visible in
            guard let screen, screen.handles("foreground") || screen.handles("resume") else { return }
            if screen.handles("foreground") { session.send(id: screen.id, event: "foreground", value: visible ? "true" : "false") }
            if visible && !wasActive && screen.handles("resume") { session.send(id: screen.id, event: "resume") }
            wasActive = visible
        }
    }

    private var active: Bool { phase == .active && app.stack.last === session }

    /// The `<Screen>` at the top of the tree, when it is the only thing there.
    private var root: ResolvedWidget? {
        if session.resolved.tree.count == 1, case .widget(let w) = session.resolved.tree[0], w.widget == "Screen" {
            return w
        }
        return nil
    }
}
#endif
