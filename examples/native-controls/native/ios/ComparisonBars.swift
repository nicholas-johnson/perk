import Charts
import SwiftUI

struct ComparisonBars: View {
    let input: PerkComparisonBars
    var body: some View {
        VStack {
            Text(input.prop_label)
            Chart {
                BarMark(x: .value("Day", "Saturday"), y: .value(input.prop_label, max(0, input.prop_first)))
                BarMark(x: .value("Day", "Sunday"), y: .value(input.prop_label, max(0, input.prop_second)))
            }.frame(height: 160)
        }
    }
}
