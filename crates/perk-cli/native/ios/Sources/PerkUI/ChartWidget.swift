#if canImport(UIKit) || os(macOS)
import PerkCore
import SwiftUI

/// Draws a numeric series as bars, a line or a heat strip.
struct ChartWidget: View {
    let w: ResolvedWidget
    @Environment(\.perkTheme) private var theme

    var body: some View {
        let values = series
        let labels = names
        let kind = w.attr("kind") ?? "bars"
        let heat = kind == "heat"
        let line = kind == "line"
        let peak = max(1, values.max() ?? 0)
        let accent = theme.color("accent") ?? .accentColor
        let high = theme.color("primary") ?? .primary
        let height = Style(w).number("height") ?? (heat ? 20 : 110)
        Canvas { context, size in
            guard !values.isEmpty else { return }
            if line {
                var path = Path()
                for (i, value) in values.enumerated() {
                    let x = values.count == 1 ? size.width / 2 : size.width * CGFloat(i) / CGFloat(values.count - 1)
                    let y = size.height - max(1, size.height * CGFloat(value / peak))
                    if i == 0 { path.move(to: CGPoint(x: x, y: y)) }
                    else { path.addLine(to: CGPoint(x: x, y: y)) }
                }
                context.stroke(path, with: .color(accent), style: StrokeStyle(lineWidth: 2, lineJoin: .round))
            } else {
                let step = size.width / CGFloat(max(1, values.count))
                let gap = min(step / 2, values.count > 40 ? 1 : 2)
                for (i, value) in values.enumerated() {
                    let fraction = value / peak
                    let bar = heat ? size.height : max(1, size.height * CGFloat(fraction))
                    let rect = CGRect(x: CGFloat(i) * step + gap / 2, y: size.height - bar,
                                      width: max(0, step - gap), height: bar)
                    let color = !heat && !line && value == peak && peak > 1 ? high : accent
                    let alpha = heat ? 0.1 + 0.9 * fraction : value == 0 ? 0.2 : 1
                    context.fill(Path(roundedRect: rect, cornerRadius: 3), with: .color(color.opacity(alpha)))
                }
            }
        }
        .frame(maxWidth: .infinity, minHeight: height, maxHeight: height)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(w.attr("label") ?? "")
        .accessibilityValue(summary(values, labels))
    }

    private var series: [Double] {
        (w.attrs["values"]?.array ?? []).prefix(366).map { item in
            let n = item.number ?? 0
            return n.isFinite ? max(0, n) : 0
        }
    }

    private var names: [String] {
        (w.attrs["labels"]?.array ?? []).compactMap(\.string)
    }

    private func summary(_ values: [Double], _ labels: [String]) -> String {
        values.enumerated().map { i, value in
            let figure = Val.numberToString(value)
            if i < labels.count, !labels[i].isEmpty { return "\(labels[i]): \(figure)" }
            return figure
        }.joined(separator: ", ")
    }
}
#endif
