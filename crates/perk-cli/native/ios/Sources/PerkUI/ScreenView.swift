#if canImport(UIKit)
import PerkCore
import SwiftUI

/// One screen of the navigation stack.
struct ScreenView: View {
    let session: ScreenSession
    @State private var focus = ControlFocus()

    var body: some View {
        content
            .navigationTitle(session.title ?? "")
            .environment(session)
            .environment(focus)
            #if PERK_WEB
            .modifier(GuardedBack(session: session))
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
                .accessibilityLabel("Loading")
        case .failed(let message):
            ContentUnavailableView {
                Label("Something went wrong", systemImage: "exclamationmark.triangle")
            } description: {
                Text(message)
            } actions: {
                Button("Retry") { session.retry() }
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
/// A screen scrolls as a whole. One that holds a `<List>` or a `<Scroll>`
/// does not, because those scroll themselves and take the room that is left.
struct ScreenBody: View {
    let session: ScreenSession

    var body: some View {
        let screen = root
        let style = screen.map { Style($0) } ?? Style.none
        let align = style.word("align") ?? "stretch"
        let column = Flex(vertical: true, gap: style.gap, align: align, justify: style.word("justify") ?? "start", fillWidth: true, fillHeight: session.scrollsItself) {
            Nodes(nodes: screen?.children ?? session.resolved.tree)
                .environment(\.flexParent, FlexParent(vertical: true, stretch: align == "stretch"))
        }
        .modifier(TextStyle(style: style))
        .padding(style.padding)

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
        .background((style.background ?? Color(uiColor: session.holdsList ? .systemGroupedBackground : .systemBackground)).ignoresSafeArea())
    }

    /// The `<Screen>` at the top of the tree, when it is the only thing there.
    private var root: ResolvedWidget? {
        if session.resolved.tree.count == 1, case .widget(let w) = session.resolved.tree[0], w.widget == "Screen" {
            return w
        }
        return nil
    }
}
#endif
