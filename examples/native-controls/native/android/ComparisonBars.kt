package dev.perk.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

@Composable
internal fun ComparisonBars(input: PerkComparisonBars) {
    val peak = maxOf(input.prop_first, input.prop_second, 1.0)
    Column {
        Text(input.prop_label)
        for ((label, value) in listOf("Saturday" to input.prop_first, "Sunday" to input.prop_second)) {
            Text("$label: $value")
            Box(Modifier.fillMaxWidth((value / peak).toFloat().coerceIn(0f, 1f))
                .height(16.dp).background(MaterialTheme.colorScheme.primary))
        }
    }
}
