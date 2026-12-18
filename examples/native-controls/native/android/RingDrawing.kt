package dev.perk.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.inset
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp

@Composable
internal fun RingDrawing(input: PerkRingDrawing) {
    val color = MaterialTheme.colorScheme.primary
    val fraction = input.prop_fraction.toFloat().coerceIn(0f, 1f)
    Canvas(Modifier.size(100.dp).semantics {
        contentDescription = input.prop_label
        progressBarRangeInfo = ProgressBarRangeInfo(fraction, 0f..1f)
    }) {
        inset(6.dp.toPx()) { drawArc(color, -90f, fraction * 360, false, style = Stroke(10.dp.toPx())) }
    }
}
