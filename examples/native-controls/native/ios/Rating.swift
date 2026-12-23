import SwiftUI

struct Rating: View {
    let input: PerkRating
    @Environment(\.perkTheme) private var theme

    var body: some View {
        HStack {
            ForEach(input.prop_choices, id: \.field_value) { choice in
                Button(ratingLabel(choice.field_value)) {
                    input.on_pick(PerkRating_event_pick(field_value: choice.field_value))
                }
                .font(theme.font("body"))
                .tint(theme.color("accent"))
            }
        }
    }
}
