#if os(macOS)
import PerkCore
import SwiftUI

/// Publish commands from the visible screen, including windows without a focused field.
struct DesktopActions {
    let back: (() -> Void)?
    let reload: (() -> Void)?
}

private struct DesktopActionsKey: FocusedValueKey {
    typealias Value = DesktopActions
}

extension FocusedValues {
    var desktopActions: DesktopActions? {
        get { self[DesktopActionsKey.self] }
        set { self[DesktopActionsKey.self] = newValue }
    }
}

public struct PerkDesktopCommands: Commands {
    @FocusedValue(\.desktopActions) private var actions

    public init() {}

    public var body: some Commands {
        CommandMenu("Navigate") {
            Button("Back") { actions?.back?() }
                .keyboardShortcut("[", modifiers: .command)
                .disabled(actions?.back == nil)
            Button("Reload") { actions?.reload?() }
                .keyboardShortcut("r", modifiers: .command)
                .disabled(actions?.reload == nil)
        }
    }
}

/// Include action controls in the Tab loop even with macOS Keyboard Navigation off.
struct DesktopAction: ViewModifier {
    let perform: () -> Void
    @Environment(\.isEnabled) private var enabled

    func body(content: Content) -> some View {
        content
            .focusable(enabled, interactions: .edit)
            .onKeyPress(keys: [.space, .return], phases: .down) { key in
                guard enabled, key.modifiers.isEmpty else { return .ignored }
                perform()
                return .handled
            }
    }
}
#endif
