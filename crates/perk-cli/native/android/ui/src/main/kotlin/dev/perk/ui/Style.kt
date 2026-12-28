package dev.perk.ui

import androidx.compose.foundation.background
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.layoutId
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.perk.core.Json
import dev.perk.core.ResolvedNode
import kotlin.math.max

/**
 * True inside a `<Stack>`, a `<Screen>`, a `<Scroll>` or a `<List>`, whose
 * children run down the screen. A `<List>` takes the room that is left in
 * one of those without being asked.
 */
internal val LocalVertical = compositionLocalOf { true }

/** A widget's style, read from the words and numbers the compiler checked. */
internal class Style(val values: Map<String, Json>) {
    constructor(widget: ResolvedNode.Widget) : this(widget.style)

    /**
     * The style with some declarations left out, for a widget that reads
     * them its own way.
     */
    fun without(vararg names: String): Style = Style(values - names.toSet())

    fun number(name: String): Float? = values[name]?.number?.toFloat()

    fun word(name: String): String? = values[name]?.string

    val hasPadding: Boolean get() = values["padding"]?.array?.size == 4

    /**
     * `padding`, as the compiler writes it: top, right, bottom, left. Left
     * is the side a line of text starts on.
     */
    val padding: PaddingValues
        get() {
            val edges = values["padding"]?.array
            if (edges == null || edges.size != 4) return PaddingValues(0.dp)
            val n = edges.map { max(0.0, it.number ?: 0.0).toFloat().dp }
            return PaddingValues(start = n[3], top = n[0], end = n[1], bottom = n[2])
        }

    val gap: Dp get() = max(0f, number("gap") ?: 0f).dp
    val grow: Float get() = max(0f, number("grow") ?: 0f)

    /**
     * `role`, `weight` and `decoration`, laid over the text style around
     * the widget.
     */
    @Composable
    fun text(around: TextStyle): TextStyle {
        val type = MaterialTheme.typography
        var style = when (word("role")) {
            "title" -> around.merge(type.headlineMedium).copy(fontWeight = FontWeight.Bold)
            "heading" -> around.merge(type.titleMedium).copy(fontWeight = FontWeight.SemiBold)
            "body" -> around.merge(type.bodyLarge)
            "caption" -> around.merge(type.bodySmall)
            else -> around
        }
        when (word("weight")) {
            "regular" -> style = style.copy(fontWeight = FontWeight.Normal)
            "medium" -> style = style.copy(fontWeight = FontWeight.Medium)
            "bold" -> style = style.copy(fontWeight = FontWeight.Bold)
        }
        when (word("decoration")) {
            "strikethrough" -> style = style.copy(textDecoration = TextDecoration.LineThrough)
            "underline" -> style = style.copy(textDecoration = TextDecoration.Underline)
            "none" -> style = style.copy(textDecoration = TextDecoration.None)
        }
        return style
    }

    /** `color`, for text. */
    @Composable
    fun color(): Color? {
        val scheme = MaterialTheme.colorScheme
        LocalPerkColors.current[word("color")]?.let { return it }
        return when (word("color")) {
            "primary" -> scheme.onSurface
            "secondary" -> scheme.onSurfaceVariant
            "accent" -> scheme.primary
            "danger" -> scheme.error
            "success" -> successColor()
            "inverse" -> scheme.surface
            else -> null
        }
    }

    /** `background`. `none` and no declaration both draw nothing. */
    @Composable
    fun background(): Color? = named(word("background"))

    @Composable
    fun backgroundEnd(): Color? = named(word("background-end"))

    val opacity: Float get() = (number("opacity") ?: 1f).coerceIn(0f, 1f)

    @Composable
    private fun named(role: String?): Color? {
        val scheme = MaterialTheme.colorScheme
        LocalPerkColors.current[role]?.let { return it }
        return when (role) {
            "surface" -> scheme.surfaceContainer
            "raised" -> scheme.surfaceContainerHigh
            "accent" -> scheme.primary
            "danger" -> scheme.error
            "success" -> successColor()
            else -> null
        }
    }

    companion object {
        /** No declarations at all. */
        val NONE = Style(emptyMap())
    }
}

/**
 * The parts of a style every widget shares: its place in the line it sits
 * in, its size, its background and its padding. The background covers the
 * padding, and `radius` rounds it.
 *
 * [inside] sits between the background and the padding, where a click
 * should be heard.
 */
@Composable
internal fun Modifier.styled(style: Style, growsByDefault: Boolean = false, inside: Modifier = Modifier): Modifier {
    val width = style.number("width")
    val height = style.number("height")
    // A list takes the room that is left in a column without being asked.
    val grow = if (style.grow > 0f) style.grow else if (growsByDefault && LocalVertical.current && height == null && style.values["grow"] == null) 1f else 0f
    var m = this.layoutId(FlexChild(grow, width != null, height != null))
    style.number("max-width")?.let { m = m.wrapContentWidth().widthIn(max = it.dp) }
    if (width != null) m = m.width(width.dp)
    if (height != null) m = m.height(height.dp)
    val background = style.background()
    val end = style.backgroundEnd()
    val shape = RoundedCornerShape((style.number("radius") ?: 0f).dp)
    if (style.opacity < 1f) m = m.graphicsLayer { alpha = style.opacity }
    if (background != null && end != null) {
        m = m.background(Brush.linearGradient(listOf(background, end)), shape)
    } else if (background != null) {
        m = m.background(background, shape)
    }
    m = m.then(inside)
    if (style.hasPadding) m = m.padding(style.padding)
    return m
}

/**
 * `role`, `weight`, `color` and `decoration`. Text inside the widget
 * inherits them.
 */
@Composable
internal fun WithText(style: Style, content: @Composable () -> Unit) {
    val text = style.text(LocalTextStyle.current)
    val color = style.color() ?: LocalContentColor.current
    CompositionLocalProvider(LocalTextStyle provides text, LocalContentColor provides color, content = content)
}
