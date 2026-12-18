import SwiftUI

struct Emphasis: View {
    let input: PerkEmphasis
    var body: some View {
        Text(input.prop_heading).bold() + Text("  ") + Text(input.prop_body)
    }
}
