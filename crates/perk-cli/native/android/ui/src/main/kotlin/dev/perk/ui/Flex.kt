package dev.perk.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasurePolicy
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.Placeable
import androidx.compose.ui.layout.layoutId
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * What a child tells the line it sits in. A widget sets it with
 * `Modifier.layoutId`.
 */
internal data class FlexChild(
    /** How much of the leftover space the child takes: the `grow` style. */
    val grow: Float = 0f,
    /** The child wrote a `width`, so the line does not stretch it across. */
    val fixedWidth: Boolean = false,
    val fixedHeight: Boolean = false,
)

/**
 * Lays children out in a line, the way `<Stack>` and `<Row>` describe it.
 *
 * Children without `grow` are measured first, each offered the space the
 * ones before it left. What remains is shared between the children with
 * `grow`, in proportion. `align` places a child across the line, and
 * `stretch` makes every child as broad as the line. `justify` places the
 * children along it.
 *
 * `Column` and `Row` do each of these, but not from words decided while the
 * app runs, and not with a child that opts out of stretching.
 *
 * Children are placed relative to the layout direction, so a row starts at
 * the right in a right-to-left language.
 */
@Composable
internal fun Flex(vertical: Boolean, gap: Dp, align: String, justify: String, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val policy = remember(vertical, gap, align, justify) { FlexPolicy(vertical, gap, align, justify) }
    Layout(content, modifier, policy)
}

private class FlexPolicy(val vertical: Boolean, val gap: Dp, val align: String, val justify: String) : MeasurePolicy {
    override fun MeasureScope.measure(measurables: List<Measurable>, constraints: Constraints): MeasureResult {
        val count = measurables.size
        val info = measurables.map { it.layoutId as? FlexChild ?: FlexChild() }
        val gapPx = gap.roundToPx()

        val mainMin = if (vertical) constraints.minHeight else constraints.minWidth
        val mainMax = if (vertical) constraints.maxHeight else constraints.maxWidth
        val crossMin = if (vertical) constraints.minWidth else constraints.minHeight
        val crossMax = if (vertical) constraints.maxWidth else constraints.maxHeight
        val bounded = mainMax != Constraints.Infinity
        val stretch = align == "stretch"

        // A line that was told its breadth stretches its children to it.
        // Otherwise the line is as broad as its broadest child, which has
        // to be asked before any child is measured.
        var breadth = -1
        if (stretch) {
            if (crossMin == crossMax) {
                breadth = crossMax
            } else {
                val widest = measurables.maxOfOrNull { if (vertical) it.maxIntrinsicWidth(mainMax) else it.maxIntrinsicHeight(mainMax) } ?: 0
                breadth = widest.coerceIn(crossMin, crossMax)
            }
        }

        fun fixedCross(i: Int) = if (vertical) info[i].fixedWidth else info[i].fixedHeight
        fun fixedMain(i: Int) = if (vertical) info[i].fixedHeight else info[i].fixedWidth

        fun limits(i: Int, mainLow: Int, mainHigh: Int): Constraints {
            val low = if (stretch && !fixedCross(i)) breadth else 0
            val high = if (stretch && !fixedCross(i)) breadth else crossMax
            return if (vertical) Constraints(low, high, mainLow, mainHigh) else Constraints(mainLow, mainHigh, low, high)
        }

        fun main(p: Placeable) = if (vertical) p.height else p.width
        fun cross(p: Placeable) = if (vertical) p.width else p.height

        val placed = arrayOfNulls<Placeable>(count)
        // The length a child takes along the line. For a child with `grow`
        // this is its share, whatever it measured.
        val lengths = IntArray(count)
        var used = gapPx * max(0, count - 1)
        val total = info.sumOf { max(0f, it.grow).toDouble() }.toFloat()

        for (i in 0 until count) {
            if (info[i].grow > 0f && bounded) continue
            val left = if (bounded) max(0, mainMax - used) else Constraints.Infinity
            val p = measurables[i].measure(limits(i, 0, left))
            placed[i] = p
            lengths[i] = main(p)
            used += lengths[i]
        }
        if (total > 0f && bounded) {
            val free = max(0, mainMax - used)
            var given = 0
            var weight = 0f
            for (i in 0 until count) {
                if (info[i].grow <= 0f) continue
                // Shares are rounded so that together they fill the space exactly.
                weight += info[i].grow
                val upTo = (free * weight / total).roundToInt()
                val share = upTo - given
                given = upTo
                placed[i] = measurables[i].measure(limits(i, if (fixedMain(i)) 0 else share, share))
                lengths[i] = share
                used += share
            }
        }

        var length = used
        if (bounded && (total > 0f || justify != "start")) length = mainMax
        length = length.coerceIn(mainMin, max(mainMin, mainMax))
        val broad = (if (breadth >= 0) breadth else placed.maxOfOrNull { cross(it!!) } ?: 0).coerceIn(crossMin, max(crossMin, crossMax))

        val free = max(0, length - used)
        var offset = 0
        var between = gapPx
        when (justify) {
            "center" -> offset = free / 2
            "end" -> offset = free
            "between" -> if (count > 1) between += free / (count - 1)
        }
        val width = if (vertical) broad else length
        val height = if (vertical) length else broad
        return layout(width, height) {
            for (i in 0 until count) {
                val p = placed[i]!!
                val across = when (align) {
                    "center" -> (broad - cross(p)) / 2
                    "end" -> broad - cross(p)
                    else -> 0
                }
                if (vertical) p.placeRelative(across, offset) else p.placeRelative(offset, across)
                offset += lengths[i] + between
            }
        }
    }
}
