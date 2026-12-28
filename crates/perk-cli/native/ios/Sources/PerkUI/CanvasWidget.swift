#if canImport(UIKit) || os(macOS)
import PerkCore
import SwiftUI

/// Draws a bounded list of fill, gradient, rect, line and circle commands.
struct CanvasWidget: View {
    let w: ResolvedWidget

    var body: some View {
        let height = Style(w).number("height") ?? 110
        Canvas { context, size in
            for command in commands {
                draw(command, in: &context, size: size)
            }
        }
        .frame(maxWidth: .infinity, minHeight: height, maxHeight: height)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(w.attr("label") ?? "")
        .modifier(Styled(style: Style(w)))
    }

    private var commands: [JSON] {
        Array((w.attrs["commands"]?.array ?? []).prefix(256))
    }

    private func draw(_ command: JSON, in context: inout GraphicsContext, size: CGSize) {
        let op = command["op"]?.string ?? ""
        switch op {
        case "fill":
            context.fill(Path(CGRect(origin: .zero, size: size)), with: .color(paint(command["color"])))
        case "linearGradient":
            let colors = (command["colors"]?.array ?? []).map { paint($0) }
            guard colors.count >= 2 else { return }
            let gradient = Gradient(colors: colors)
            context.fill(Path(CGRect(origin: .zero, size: size)), with: .linearGradient(gradient, startPoint: point(command["from"]?.string, size), endPoint: point(command["to"]?.string, size)))
        case "rect":
            let rect = CGRect(x: frac(command["x"]) * size.width, y: frac(command["y"]) * size.height,
                              width: frac(command["width"]) * size.width, height: frac(command["height"]) * size.height)
            let radius = CGFloat(command["radius"]?.number ?? 0)
            context.fill(Path(roundedRect: rect, cornerRadius: radius), with: .color(paint(command["color"])))
        case "line":
            var path = Path()
            path.move(to: CGPoint(x: frac(command["x1"]) * size.width, y: frac(command["y1"]) * size.height))
            path.addLine(to: CGPoint(x: frac(command["x2"]) * size.width, y: frac(command["y2"]) * size.height))
            context.stroke(path, with: .color(paint(command["color"])), lineWidth: CGFloat(command["width"]?.number ?? 1))
        case "circle":
            let r = frac(command["r"]) * min(size.width, size.height)
            let rect = CGRect(x: frac(command["x"]) * size.width - r, y: frac(command["y"]) * size.height - r, width: r * 2, height: r * 2)
            context.fill(Path(ellipseIn: rect), with: .color(paint(command["color"])))
        default:
            break
        }
    }

    private func frac(_ value: JSON?) -> CGFloat {
        CGFloat(value?.number ?? 0)
    }

    private func point(_ name: String?, _ size: CGSize) -> CGPoint {
        switch name {
        case "top": return CGPoint(x: size.width / 2, y: 0)
        case "bottom": return CGPoint(x: size.width / 2, y: size.height)
        case "leading": return CGPoint(x: 0, y: size.height / 2)
        case "trailing": return CGPoint(x: size.width, y: size.height / 2)
        case "topTrailing": return CGPoint(x: size.width, y: 0)
        case "bottomLeading": return CGPoint(x: 0, y: size.height)
        case "bottomTrailing": return CGPoint(x: size.width, y: size.height)
        default: return CGPoint(x: 0, y: 0)
        }
    }

    private func paint(_ value: JSON?) -> Color {
        let raw = value?.string ?? ""
        if raw.hasPrefix("#") { return hex(raw) }
        switch raw {
        case "accent": return .accentColor
        case "danger": return .red
        case "success": return .green
        case "secondary": return .secondary
        case "inverse": return Color.screenBackground(grouped: false)
        default: return .primary
        }
    }

    private func hex(_ value: String) -> Color {
        let hex = String(value.dropFirst())
        let full = hex.count == 3 ? hex.map { "\($0)\($0)" }.joined() : hex
        guard full.count == 6 || full.count == 8, let n = UInt32(full.suffix(6), radix: 16) else { return .primary }
        let alpha = full.count == 8 ? Double(UInt32(full.prefix(2), radix: 16) ?? 255) / 255 : 1
        return Color(red: Double(n >> 16) / 255, green: Double(n >> 8 & 255) / 255, blue: Double(n & 255) / 255, opacity: alpha)
    }
}

/// Heading plus inline emphasis, using the same `**bold**` and `*italic*` marks as `<Text format="rich">`.
struct RichTextWidget: View {
    let w: ResolvedWidget

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if let heading = w.attr("heading"), !heading.isEmpty {
                Text(heading).font(.headline)
            }
            rich(w.attr("value") ?? text(of: w))
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .modifier(Styled(style: Style(w)))
        .accessibilityElement(children: .combine)
    }

    private func rich(_ value: String) -> Text {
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
}
#endif
