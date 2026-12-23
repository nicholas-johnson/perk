package dev.perk.ui

import android.os.Build
import dev.perk.core.Json
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.sp
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalContext

/**
 * Material 3, in light or dark as the phone is set.
 *
 * With `[native] accent` in `perk.toml`, the colours are built around it.
 * Without it the app takes the phone's own colours on Android 12 and later,
 * and Material's defaults before that.
 */
@Composable
internal fun PerkTheme(accent: Color?, content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val scheme = when {
        accent != null -> if (dark) darkAround(accent) else lightAround(accent)
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.S -> if (dark) dynamicDarkColorScheme(LocalContext.current) else dynamicLightColorScheme(LocalContext.current)
        dark -> darkColorScheme()
        else -> lightColorScheme()
    }
    MaterialTheme(colorScheme = scheme, content = content)
}

/** `#rgb` or `#rrggbb` as a colour, or `null` when it is neither. */
internal fun parseColor(text: String?): Color? {
    var hex = text?.trim()?.removePrefix("#") ?: return null
    if (hex.length == 3) hex = hex.map { "$it$it" }.joinToString("")
    if (hex.length != 6) return null
    val rgb = hex.toLongOrNull(16) ?: return null
    return Color(0xFF000000 or rgb)
}

/** Black or white, whichever reads better on [color]. */
private fun on(color: Color): Color = if (color.luminance() > 0.45f) Color(0xFF16161A) else Color.White

private fun lightAround(accent: Color): ColorScheme {
    val paper = lerp(Color.White, accent, 0.015f)
    val ink = lerp(Color(0xFF16161A), accent, 0.08f)
    fun layer(t: Float) = lerp(paper, ink, t)
    val container = lerp(Color.White, accent, 0.14f)
    return lightColorScheme(
        primary = accent,
        onPrimary = on(accent),
        primaryContainer = container,
        onPrimaryContainer = lerp(accent, Color.Black, 0.6f),
        inversePrimary = lerp(accent, Color.White, 0.5f),
        secondary = lerp(accent, ink, 0.35f),
        onSecondary = Color.White,
        secondaryContainer = container,
        onSecondaryContainer = lerp(accent, Color.Black, 0.6f),
        tertiary = lerp(accent, ink, 0.2f),
        onTertiary = Color.White,
        tertiaryContainer = container,
        onTertiaryContainer = lerp(accent, Color.Black, 0.6f),
        background = paper,
        onBackground = ink,
        surface = paper,
        onSurface = ink,
        surfaceVariant = layer(0.07f),
        onSurfaceVariant = layer(0.62f),
        surfaceTint = accent,
        inverseSurface = layer(0.88f),
        inverseOnSurface = paper,
        outline = layer(0.45f),
        outlineVariant = layer(0.16f),
        surfaceBright = paper,
        surfaceDim = layer(0.1f),
        surfaceContainerLowest = Color.White,
        surfaceContainerLow = layer(0.025f),
        surfaceContainer = layer(0.045f),
        surfaceContainerHigh = layer(0.07f),
        surfaceContainerHighest = layer(0.095f),
    )
}

private fun darkAround(accent: Color): ColorScheme {
    // A dark accent is lifted so it can be read on a dark screen.
    val bright = if (accent.luminance() < 0.3f) lerp(accent, Color.White, 0.4f) else accent
    val paper = lerp(Color(0xFF121214), accent, 0.03f)
    val ink = lerp(Color(0xFFE8E8EC), accent, 0.04f)
    fun layer(t: Float) = lerp(paper, ink, t)
    val container = lerp(paper, accent, 0.32f)
    return darkColorScheme(
        primary = bright,
        onPrimary = on(bright),
        primaryContainer = container,
        onPrimaryContainer = lerp(bright, Color.White, 0.6f),
        inversePrimary = lerp(accent, Color.Black, 0.2f),
        secondary = lerp(bright, ink, 0.35f),
        onSecondary = Color(0xFF16161A),
        secondaryContainer = container,
        onSecondaryContainer = lerp(bright, Color.White, 0.6f),
        tertiary = lerp(bright, ink, 0.2f),
        onTertiary = Color(0xFF16161A),
        tertiaryContainer = container,
        onTertiaryContainer = lerp(bright, Color.White, 0.6f),
        background = paper,
        onBackground = ink,
        surface = paper,
        onSurface = ink,
        surfaceVariant = layer(0.14f),
        onSurfaceVariant = layer(0.68f),
        surfaceTint = bright,
        inverseSurface = ink,
        inverseOnSurface = layer(0.12f),
        outline = layer(0.5f),
        outlineVariant = layer(0.2f),
        surfaceBright = layer(0.16f),
        surfaceDim = paper,
        surfaceContainerLowest = lerp(paper, Color.Black, 0.4f),
        surfaceContainerLow = layer(0.04f),
        surfaceContainer = layer(0.065f),
        surfaceContainerHigh = layer(0.1f),
        surfaceContainerHighest = layer(0.14f),
    )
}

/** Green that reads on the page, for `color: success` and `background: success`. */
@Composable
internal fun successColor(): Color = if (isSystemInDarkTheme()) Color(0xFF6BCB8B) else Color(0xFF1E7B3C)

internal val LocalPerkColors = staticCompositionLocalOf<Map<String, Color>> { emptyMap() }

@Composable
internal fun NamedTheme(theme: Json?, content: @Composable () -> Unit) {
    val colors = theme?.get(if (isSystemInDarkTheme()) "dark" else "light")?.obj.orEmpty()
        .mapNotNull { (key, value) -> parseColor(value.string)?.let { key to it } }.toMap()
    val base = MaterialTheme.colorScheme
    val scheme = base.copy(
        primary = colors["accent"] ?: base.primary,
        onPrimary = colors["inverse"] ?: colors["accent"]?.let { on(it) } ?: base.onPrimary,
        onSurface = colors["primary"] ?: base.onSurface,
        onBackground = colors["primary"] ?: base.onBackground,
        onSurfaceVariant = colors["secondary"] ?: base.onSurfaceVariant,
        surface = colors["surface"] ?: base.surface,
        background = colors["surface"] ?: base.background,
        surfaceContainer = colors["surface"] ?: base.surfaceContainer,
        surfaceContainerHigh = colors["raised"] ?: base.surfaceContainerHigh,
        error = colors["danger"] ?: base.error,
    )
    fun TextStyle.role(name: String): TextStyle {
        val family = when (theme?.get("fonts")?.get(name)?.string) {
            "serif" -> FontFamily.Serif
            "monospace" -> FontFamily.Monospace
            "sans" -> FontFamily.SansSerif
            "system" -> FontFamily.Default
            else -> fontFamily
        }
        val size = theme?.get("sizes")?.get(name)?.number
        return copy(fontFamily = family, fontSize = size?.sp ?: fontSize,
                    lineHeight = size?.let { (it * 1.35).sp } ?: lineHeight)
    }
    val t = MaterialTheme.typography
    val type = t.copy(headlineMedium = t.headlineMedium.role("title"), titleMedium = t.titleMedium.role("heading"),
        bodyLarge = t.bodyLarge.role("body"), bodySmall = t.bodySmall.role("caption"), labelLarge = t.labelLarge.role("body"))
    CompositionLocalProvider(LocalPerkColors provides colors) {
        MaterialTheme(colorScheme = scheme, typography = type, content = content)
    }
}
