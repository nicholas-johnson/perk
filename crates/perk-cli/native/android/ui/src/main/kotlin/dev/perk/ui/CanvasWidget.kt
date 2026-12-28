package dev.perk.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.perk.core.Json
import dev.perk.core.ResolvedNode.Widget

/** Draws a bounded list of fill, gradient, rect, line and circle commands. */
@Composable
internal fun CanvasWidget(w: Widget) {
    val height = Style(w).number("height") ?: 110f
    val commands = (w.attrs["commands"]?.array ?: emptyList()).take(256)
    val accent = MaterialTheme.colorScheme.primary
    val danger = MaterialTheme.colorScheme.error
    val secondary = MaterialTheme.colorScheme.onSurfaceVariant
    val primary = MaterialTheme.colorScheme.onSurface
    val inverse = MaterialTheme.colorScheme.surface
    Canvas(
        Modifier.styled(Style(w)).fillMaxWidth().height(height.dp).semantics {
            contentDescription = w.attr("label").orEmpty()
        }
    ) {
        fun paint(value: Json?): Color {
            val raw = value?.string.orEmpty()
            if (raw.startsWith("#")) return hex(raw)
            return when (raw) {
                "accent" -> accent
                "danger" -> danger
                "success" -> Color(0xFF2E7D32)
                "secondary" -> secondary
                "inverse" -> inverse
                else -> primary
            }
        }
        fun frac(value: Json?) = (value?.number ?: 0.0).toFloat()
        fun point(name: String?) = when (name) {
            "top" -> Offset(size.width / 2, 0f)
            "bottom" -> Offset(size.width / 2, size.height)
            "leading" -> Offset(0f, size.height / 2)
            "trailing" -> Offset(size.width, size.height / 2)
            "topTrailing" -> Offset(size.width, 0f)
            "bottomLeading" -> Offset(0f, size.height)
            "bottomTrailing" -> Offset(size.width, size.height)
            else -> Offset.Zero
        }
        for (command in commands) {
            when (command["op"]?.string) {
                "fill" -> drawRect(paint(command["color"]))
                "linearGradient" -> {
                    val colors = command["colors"]?.array.orEmpty().map(::paint)
                    if (colors.size >= 2) {
                        drawRect(Brush.linearGradient(colors, point(command["from"]?.string), point(command["to"]?.string)))
                    }
                }
                "rect" -> drawRoundRect(
                    paint(command["color"]),
                    Offset(frac(command["x"]) * size.width, frac(command["y"]) * size.height),
                    Size(frac(command["width"]) * size.width, frac(command["height"]) * size.height),
                    CornerRadius((command["radius"]?.number ?: 0.0).toFloat()),
                )
                "line" -> drawLine(
                    paint(command["color"]),
                    Offset(frac(command["x1"]) * size.width, frac(command["y1"]) * size.height),
                    Offset(frac(command["x2"]) * size.width, frac(command["y2"]) * size.height),
                    strokeWidth = (command["width"]?.number ?: 1.0).toFloat(),
                    cap = StrokeCap.Round,
                )
                "circle" -> {
                    val r = frac(command["r"]) * minOf(size.width, size.height)
                    drawCircle(paint(command["color"]), r, Offset(frac(command["x"]) * size.width, frac(command["y"]) * size.height))
                }
            }
        }
    }
}

private fun hex(value: String): Color {
    val hex = value.drop(1)
    val full = if (hex.length == 3) hex.map { "$it$it" }.joinToString("") else hex
    val n = full.takeLast(6).toIntOrNull(16) ?: return Color.Unspecified
    val alpha = if (full.length == 8) (full.take(2).toIntOrNull(16) ?: 255) / 255f else 1f
    return Color(((n shr 16) and 255) / 255f, ((n shr 8) and 255) / 255f, (n and 255) / 255f, alpha)
}

private val emphasis = Regex("""\*\*([^*\n]+)\*\*|\*([^*\n]+)\*""")

/** Heading plus inline emphasis, using the same marks as `<Text format="rich">`. */
@Composable
internal fun RichTextWidget(w: Widget) {
    val value = w.attr("value") ?: textOf(w)
    val rich = buildAnnotatedString {
        var start = 0
        for (match in emphasis.findAll(value)) {
            append(value.substring(start, match.range.first))
            val bold = match.groups[1] != null
            withStyle(if (bold) SpanStyle(fontWeight = FontWeight.Bold) else SpanStyle(fontStyle = FontStyle.Italic)) {
                append(match.groupValues[if (bold) 1 else 2])
            }
            start = match.range.last + 1
        }
        append(value.substring(start))
    }
    Column(Modifier.styled(Style(w)).fillMaxWidth()) {
        w.attr("heading")?.takeIf { it.isNotEmpty() }?.let {
            Text(it, style = MaterialTheme.typography.titleMedium, modifier = Modifier.semantics { heading() })
        }
        Text(rich)
    }
}
