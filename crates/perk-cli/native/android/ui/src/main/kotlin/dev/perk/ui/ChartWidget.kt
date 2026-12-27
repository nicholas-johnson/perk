package dev.perk.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import dev.perk.core.ResolvedNode.Widget
import dev.perk.core.Val
import kotlin.math.max

/** Draws a numeric series as bars, a line or a heat strip. */
@Composable
internal fun ChartWidget(w: Widget) {
    val values = (w.attrs["values"]?.array ?: emptyList()).take(366).map { item ->
        val n = item.number ?: 0.0
        if (n.isFinite()) max(0.0, n) else 0.0
    }
    val labels = (w.attrs["labels"]?.array ?: emptyList()).mapNotNull { it.string }
    val kind = w.attr("kind") ?: "bars"
    val heat = kind == "heat"
    val line = kind == "line"
    val peak = max(1.0, values.maxOrNull() ?: 0.0)
    val accent = MaterialTheme.colorScheme.primary
    val high = MaterialTheme.colorScheme.onSurface
    val height = Style(w).number("height") ?: if (heat) 20f else 110f
    val summary = values.mapIndexed { i, value ->
        val figure = Val.numberToString(value)
        labels.getOrNull(i)?.takeIf { it.isNotEmpty() }?.let { "$it: $figure" } ?: figure
    }.joinToString(", ")
    Canvas(
        Modifier.fillMaxWidth().height(height.dp).semantics {
            contentDescription = w.attr("label").orEmpty()
            stateDescription = summary
        }
    ) {
        if (values.isEmpty()) return@Canvas
        if (line) {
            val path = androidx.compose.ui.graphics.Path()
            values.forEachIndexed { i, value ->
                val x = if (values.size == 1) size.width / 2 else size.width * i / (values.size - 1)
                val y = size.height - max(1.dp.toPx(), size.height * (value / peak).toFloat())
                if (i == 0) path.moveTo(x, y) else path.lineTo(x, y)
            }
            drawPath(path, accent, style = Stroke(2.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round))
        } else {
            val step = size.width / max(1, values.size)
            val gap = minOf(step / 2, (if (values.size > 40) 1 else 2).dp.toPx())
            values.forEachIndexed { i, value ->
                val fraction = (value / peak).toFloat()
                val bar = if (heat) size.height else max(1.dp.toPx(), size.height * fraction)
                val color = if (!heat && value == peak && peak > 1) high else accent
                val alpha = if (heat) 0.1f + 0.9f * fraction else if (value == 0.0) 0.2f else 1f
                drawRoundRect(
                    color.copy(alpha = alpha),
                    Offset(i * step + gap / 2, size.height - bar),
                    Size(max(0f, step - gap), bar),
                    CornerRadius(3.dp.toPx()),
                )
            }
        }
    }
}
