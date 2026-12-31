package com.emmaneyboy.multdnstt.ui.theme

import android.os.Build
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import com.emmaneyboy.multdnstt.data.model.ThemeMode

/**
 * Design tokens for the cockpit-style UI. Mirrors the palette of the
 * MultDnstt Mini Android demo (deep teal accent, layered dark surfaces, and
 * soft semantic colours for health states).
 */
@Immutable
data class AppPalette(
    val isDark: Boolean,
    val bg: Color,
    val pane: Color,
    val surface: Color,
    val surface2: Color,
    val surface3: Color,
    val border: Color,
    val border2: Color,
    val text: Color,
    val muted: Color,
    val faint: Color,
    val accent: Color,
    val accentHi: Color,
    val accentSoft: Color,
    val onAccent: Color,
    val green: Color,
    val greenSoft: Color,
    val amber: Color,
    val amberSoft: Color,
    val red: Color,
    val redSoft: Color,
    val blue: Color,
    val blueSoft: Color,
)

private val DarkPalette = AppPalette(
    isDark = true,
    bg = Color(0xFF0D1214),
    pane = Color(0xFF11181B),
    surface = Color(0xFF151D20),
    surface2 = Color(0xFF1A2428),
    surface3 = Color(0xFF202C31),
    border = Color(0x13FFFFFF),
    border2 = Color(0x24FFFFFF),
    text = Color(0xFFE9F0F2),
    muted = Color(0xFF93A3A9),
    faint = Color(0xFF6B7B81),
    accent = Color(0xFF0E8A95),
    accentHi = Color(0xFF35C2C8),
    accentSoft = Color(0x2435C2C8),
    onAccent = Color(0xFFFFFFFF),
    green = Color(0xFF45C486),
    greenSoft = Color(0x2445C486),
    amber = Color(0xFFE3A640),
    amberSoft = Color(0x24E3A640),
    red = Color(0xFFEC6A62),
    redSoft = Color(0x24EC6A62),
    blue = Color(0xFF62AEF5),
    blueSoft = Color(0x2462AEF5),
)

private val LightPalette = AppPalette(
    isDark = false,
    bg = Color(0xFFF2F5F6),
    pane = Color(0xFFE9EEF0),
    surface = Color(0xFFFFFFFF),
    surface2 = Color(0xFFF4F7F8),
    surface3 = Color(0xFFE7EDEF),
    border = Color(0x170A1E23),
    border2 = Color(0x290A1E23),
    text = Color(0xFF142023),
    muted = Color(0xFF586A70),
    faint = Color(0xFF7B8B91),
    accent = Color(0xFF087E8C),
    accentHi = Color(0xFF087E8C),
    accentSoft = Color(0x1C087E8C),
    onAccent = Color(0xFFFFFFFF),
    green = Color(0xFF168A52),
    greenSoft = Color(0x1C168A52),
    amber = Color(0xFFA86A05),
    amberSoft = Color(0x1FA86A05),
    red = Color(0xFFC33A33),
    redSoft = Color(0x1CC33A33),
    blue = Color(0xFF1F6FC4),
    blueSoft = Color(0x1C1F6FC4),
)

val LocalPalette = staticCompositionLocalOf { DarkPalette }

private fun darkScheme(p: AppPalette) = darkColorScheme(
    primary = p.accent,
    onPrimary = p.onAccent,
    primaryContainer = Color(0xFF123B40),
    onPrimaryContainer = p.accentHi,
    secondary = p.blue,
    onSecondary = Color(0xFF072033),
    secondaryContainer = Color(0xFF1A3247),
    onSecondaryContainer = p.blue,
    tertiary = p.amber,
    onTertiary = Color(0xFF2A1C02),
    tertiaryContainer = Color(0xFF3A2C12),
    onTertiaryContainer = Color(0xFFF0C987),
    error = p.red,
    onError = Color(0xFF2B0C0A),
    errorContainer = Color(0xFF3A1A18),
    onErrorContainer = Color(0xFFFFB4AE),
    background = p.bg,
    onBackground = p.text,
    surface = p.surface,
    onSurface = p.text,
    surfaceVariant = p.surface2,
    onSurfaceVariant = p.muted,
    outline = p.faint,
    outlineVariant = p.border,
    surfaceContainerLowest = p.bg,
    surfaceContainerLow = p.surface,
    surfaceContainer = p.surface,
    surfaceContainerHigh = p.surface2,
    surfaceContainerHighest = p.surface3,
    inverseSurface = p.text,
    inverseOnSurface = p.bg,
)

private fun lightScheme(p: AppPalette) = lightColorScheme(
    primary = p.accent,
    onPrimary = p.onAccent,
    primaryContainer = Color(0xFFD5ECEE),
    onPrimaryContainer = p.accentHi,
    secondary = p.blue,
    onSecondary = Color(0xFFFFFFFF),
    secondaryContainer = Color(0xFFDCEAF9),
    onSecondaryContainer = p.blue,
    tertiary = p.amber,
    onTertiary = Color(0xFFFFFFFF),
    tertiaryContainer = Color(0xFFF6E5C8),
    onTertiaryContainer = p.amber,
    error = p.red,
    onError = Color(0xFFFFFFFF),
    errorContainer = Color(0xFFF6DAD8),
    onErrorContainer = p.red,
    background = p.bg,
    onBackground = p.text,
    surface = p.surface,
    onSurface = p.text,
    surfaceVariant = p.surface2,
    onSurfaceVariant = p.muted,
    outline = p.faint,
    outlineVariant = p.border,
    surfaceContainerLowest = p.surface,
    surfaceContainerLow = p.surface,
    surfaceContainer = p.surface,
    surfaceContainerHigh = p.surface2,
    surfaceContainerHighest = p.surface3,
    inverseSurface = p.text,
    inverseOnSurface = p.surface,
)

private val AppTypography = Typography().let {
    it.copy(
        headlineSmall = it.headlineSmall.copy(fontWeight = FontWeight.Bold),
        headlineMedium = it.headlineMedium.copy(fontWeight = FontWeight.Bold),
        titleLarge = it.titleLarge.copy(fontWeight = FontWeight.Bold),
        titleMedium = it.titleMedium.copy(fontWeight = FontWeight.Bold),
        titleSmall = it.titleSmall.copy(fontWeight = FontWeight.Bold),
    )
}

private val AppShapes = Shapes(
    small = RoundedCornerShape(10.dp),
    medium = RoundedCornerShape(16.dp),
    large = RoundedCornerShape(22.dp),
)

@Composable
fun MultDnsttTheme(mode: String, content: @Composable () -> Unit) {
    val dark = when (ThemeMode.fromWire(mode)) {
        ThemeMode.DARK -> true
        ThemeMode.LIGHT -> false
        ThemeMode.SYSTEM -> isSystemInDarkTheme()
    }
    val palette = if (dark) DarkPalette else LightPalette
    val view = LocalView.current
    if (!view.isInEditMode) {
        SideEffect {
            val activity = view.context as? android.app.Activity ?: return@SideEffect
            val controller = WindowCompat.getInsetsController(activity.window, view)
            controller.isAppearanceLightStatusBars = !dark
            controller.isAppearanceLightNavigationBars = !dark
        }
    }

    CompositionLocalProvider(LocalPalette provides palette) {
        MaterialTheme(
            colorScheme = if (dark) darkScheme(palette) else lightScheme(palette),
            typography = AppTypography,
            shapes = AppShapes,
            content = content,
        )
    }
}
