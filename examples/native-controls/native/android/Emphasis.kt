package dev.perk.ui

import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight

@Composable
internal fun Emphasis(input: PerkEmphasis) {
    Text(buildAnnotatedString {
        withStyle(SpanStyle(fontWeight = FontWeight.Bold)) { append(input.prop_heading) }
        append("  ")
        append(input.prop_body)
    })
}
