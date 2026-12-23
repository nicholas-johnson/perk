package dev.perk.ui

import androidx.compose.foundation.layout.Row
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable

@Composable
internal fun Rating(input: PerkRating) {
    Row {
        for (choice in input.prop_choices) {
            TextButton(onClick = { input.on_pick(PerkRating_event_pick(choice.field_value)) }) {
                Text(ratingLabel(choice.field_value), style = MaterialTheme.typography.bodyLarge)
            }
        }
    }
}
