#if canImport(UIKit) || os(macOS)
import PerkCore
import SwiftUI

extension Color {
    static func screenBackground(grouped: Bool) -> Color {
        #if os(macOS)
        Color(nsColor: grouped ? .underPageBackgroundColor : .windowBackgroundColor)
        #else
        Color(uiColor: grouped ? .systemGroupedBackground : .systemBackground)
        #endif
    }
}

/// The container a widget sits in, which decides what `grow` and
/// `align: stretch` mean for it.
struct FlexParent: Equatable {
    /// True in a `<Stack>`, a `<Screen>`, a `<Scroll>` or a `<List>`.
    var vertical = true
    /// True when the container's `align` is `stretch`.
    var stretch = true
}

private struct FlexParentKey: EnvironmentKey {
    static let defaultValue = FlexParent()
}

extension EnvironmentValues {
    var flexParent: FlexParent {
        get { self[FlexParentKey.self] }
        set { self[FlexParentKey.self] = newValue }
    }
}

/// A widget's style, read from the words and numbers the compiler checked.
struct Style {
    let values: [String: JSON]

    init(_ widget: ResolvedWidget) {
        values = widget.style
    }

    private init(values: [String: JSON]) {
        self.values = values
    }

    /// No declarations at all.
    static let none = Style(values: [:])

    /// The style with some declarations left out, for a widget that reads
    /// them its own way.
    func without(_ names: String...) -> Style {
        var values = values
        for name in names { values[name] = nil }
        return Style(values: values)
    }

    func number(_ name: String) -> CGFloat? {
        values[name]?.number.map { CGFloat($0) }
    }

    func word(_ name: String) -> String? {
        values[name]?.string
    }

    /// `padding`, as the compiler writes it: top, right, bottom, left.
    var padding: EdgeInsets {
        guard let edges = values["padding"]?.array, edges.count == 4 else { return EdgeInsets() }
        let n = edges.map { CGFloat($0.number ?? 0) }
        return EdgeInsets(top: n[0], leading: n[3], bottom: n[2], trailing: n[1])
    }

    var gap: CGFloat { number("gap") ?? 0 }
    var grow: CGFloat { number("grow") ?? 0 }

    /// `role` and `weight` as a font. `nil` leaves the font around it.
    var font: Font? {
        let role = word("role")
        let weight = word("weight")
        if role == nil, weight == nil { return nil }
        var font: Font
        switch role {
        case "title": font = .title.weight(.bold)
        case "heading": font = .headline
        case "caption": font = .footnote
        default: font = .body
        }
        switch weight {
        case "regular": font = font.weight(.regular)
        case "medium": font = font.weight(.medium)
        case "bold": font = font.weight(.bold)
        default: break
        }
        return font
    }

    /// `color`, for text.
    var color: Color? {
        switch word("color") {
        case "primary": return .primary
        case "secondary": return .secondary
        case "accent": return .accentColor
        case "danger": return .red
        case "success": return .green
        case "inverse": return Color.screenBackground(grouped: false)
        default: return nil
        }
    }

    /// `background`. `none` and no declaration both draw nothing.
    var background: Color? {
        switch word("background") {
        #if os(macOS)
        case "surface": return Color(nsColor: .controlBackgroundColor)
        case "raised": return Color(nsColor: .textBackgroundColor)
        #else
        case "surface": return Color(uiColor: .secondarySystemBackground)
        case "raised": return Color(uiColor: .tertiarySystemBackground)
        #endif
        case "accent": return .accentColor
        case "danger": return .red
        case "success": return .green
        default: return nil
        }
    }
}

/// The parts of a style every widget shares: text, padding, size and
/// background, applied in that order so the background covers the padding.
/// `radius` rounds the background.
struct Styled: ViewModifier {
    let style: Style
    /// Grow in a vertical container without being asked, as a list does.
    var growsByDefault = false
    @Environment(\.flexParent) private var parent

    func body(content: Content) -> some View {
        let width = style.number("width")
        let height = style.number("height")
        let grow = style.grow > 0 ? style.grow : (growsByDefault && parent.vertical && height == nil && style.values["grow"] == nil ? 1 : 0)
        let wide = width == nil && (parent.vertical ? parent.stretch : grow > 0)
        let tall = height == nil && (parent.vertical ? grow > 0 : parent.stretch)
        return content
            .modifier(TextStyle(style: style))
            .padding(style.padding)
            .frame(width: width, height: height, alignment: .topLeading)
            .frame(maxWidth: style.number("max-width"))
            .frame(maxWidth: wide ? .infinity : nil, maxHeight: tall ? .infinity : nil, alignment: alignment)
            .background {
                RoundedRectangle(cornerRadius: style.number("radius") ?? 0, style: .continuous).fill(style.background ?? .clear)
            }
            .layoutValue(key: GrowKey.self, value: grow)
    }

    /// Where a leaf sits in a frame larger than itself. `align` on the
    /// widget itself moves it along the line of text.
    private var alignment: Alignment {
        let vertical: VerticalAlignment = parent.vertical ? .top : .center
        switch style.word("align") {
        case "center": return Alignment(horizontal: .center, vertical: vertical)
        case "end": return Alignment(horizontal: .trailing, vertical: vertical)
        default: return Alignment(horizontal: .leading, vertical: vertical)
        }
    }
}

/// `role`, `weight`, `color` and `decoration`. Text inside the widget
/// inherits them.
struct TextStyle: ViewModifier {
    let style: Style

    func body(content: Content) -> some View {
        let decoration = style.word("decoration")
        return content
            .fontIfSet(style.font)
            .foregroundIfSet(style.color)
            .strikethrough(decoration == "strikethrough")
            .underline(decoration == "underline")
    }
}

extension View {
    /// Sets the font, or leaves the one around it. Written with the
    /// environment so the view is the same view either way and keeps its state.
    func fontIfSet(_ font: Font?) -> some View {
        transformEnvironment(\.font) { current in
            if let font { current = font }
        }
    }

    @ViewBuilder
    func foregroundIfSet(_ color: Color?) -> some View {
        if let color { self.foregroundStyle(color) } else { self }
    }

    @ViewBuilder
    func labelIfSet(_ label: String?) -> some View {
        if let label, !label.isEmpty { self.accessibilityLabel(label) } else { self }
    }
}
#endif
