#if canImport(UIKit) || os(macOS)
import PerkCore
import SwiftUI

/// App-provided controls can read the same palette as the built-in views.
struct PerkTheme: Sendable {
    var definition: JSON?
    var dark = false
    var scale: CGFloat = 1

    func color(_ role: String?) -> Color? {
        guard let role, let s = definition?[dark ? "dark" : "light"]?[role]?.string else { return nil }
        let hex = String(s.dropFirst())
        let full = hex.count == 3 ? hex.map { "\($0)\($0)" }.joined() : hex
        guard let n = Int(full, radix: 16) else { return nil }
        return Color(red: Double(n >> 16) / 255, green: Double(n >> 8 & 255) / 255, blue: Double(n & 255) / 255)
    }

    func font(_ role: String?, weight: String? = nil) -> Font? {
        guard let role else { return nil }
        let family = definition?["fonts"]?[role]?.string
        let size = definition?["sizes"]?[role]?.number
        guard family != nil || size != nil else { return nil }
        let design: Font.Design = family == "serif" ? .serif : family == "monospace" ? .monospaced : .default
        let style: Font.TextStyle = role == "title" ? .title : role == "heading" ? .headline : role == "caption" ? .footnote : .body
        let font = size.map { Font.system(size: CGFloat($0) * scale, design: design) } ?? .system(style, design: design)
        switch weight {
        case "regular": return font.weight(.regular)
        case "medium": return font.weight(.medium)
        case "bold": return font.bold()
        default: return role == "title" ? font.bold() : font
        }
    }
}

private struct ThemeKey: EnvironmentKey {
    static let defaultValue = PerkTheme()
}

extension EnvironmentValues {
    var perkTheme: PerkTheme {
        get { self[ThemeKey.self] }
        set { self[ThemeKey.self] = newValue }
    }
}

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
    var background: Color? { named(word("background")) }

    /// The far stop of a linear gradient, when `background-end` is set.
    var backgroundEnd: Color? { named(word("background-end")) }

    var opacity: Double { min(1, max(0, values["opacity"]?.number ?? 1)) }

    private func named(_ role: String?) -> Color? {
        switch role {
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

    var gradientStart: UnitPoint {
        switch word("gradient") {
        case "bottom", "bottomLeading", "bottomTrailing": return .bottom
        case "leading": return .leading
        case "trailing": return .trailing
        case "topTrailing": return .topTrailing
        default: return word("gradient") == "topLeading" || word("background-end") != nil ? .topLeading : .top
        }
    }

    var gradientEnd: UnitPoint {
        switch word("gradient") {
        case "top", "topLeading", "topTrailing": return .top
        case "leading": return .leading
        case "trailing": return .trailing
        case "bottomLeading": return .bottomLeading
        case "bottomTrailing": return .bottomTrailing
        default: return .bottomTrailing
        }
    }
}

/// The parts of a style every widget shares: text, padding, size and
/// background, applied in that order so the background covers the padding.
/// `radius` rounds the background.
struct Styled: ViewModifier {
    @Environment(\.perkTheme) private var theme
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
            .opacity(style.opacity)
            .background {
                let start = theme.color(style.word("background")) ?? style.background
                let end = theme.color(style.word("background-end")) ?? style.backgroundEnd
                let shape = RoundedRectangle(cornerRadius: style.number("radius") ?? 0, style: .continuous)
                if let start, let end {
                    shape.fill(LinearGradient(colors: [start, end], startPoint: style.gradientStart, endPoint: style.gradientEnd))
                } else {
                    shape.fill(start ?? .clear)
                }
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
    @Environment(\.perkTheme) private var theme
    let style: Style

    func body(content: Content) -> some View {
        let decoration = style.word("decoration")
        return content
            .fontIfSet(theme.font(style.word("role"), weight: style.word("weight")) ?? style.font)
            .foregroundIfSet(theme.color(style.word("color")) ?? style.color)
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
