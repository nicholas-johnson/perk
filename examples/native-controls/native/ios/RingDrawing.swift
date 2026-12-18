import SwiftUI

struct RingDrawing: View {
    let input: PerkRingDrawing
    var body: some View {
        let value = min(1, max(0, input.prop_fraction))
        Canvas { context, size in
            var path = Path()
            path.addArc(center: CGPoint(x: size.width / 2, y: size.height / 2),
                        radius: min(size.width, size.height) / 2 - 6,
                        startAngle: .degrees(-90), endAngle: .degrees(360 * value - 90), clockwise: false)
            context.stroke(path, with: .color(.accentColor), lineWidth: 10)
        }.frame(width: 100, height: 100)
            .accessibilityLabel(input.prop_label)
            .accessibilityValue(value.formatted(.percent))
    }
}
