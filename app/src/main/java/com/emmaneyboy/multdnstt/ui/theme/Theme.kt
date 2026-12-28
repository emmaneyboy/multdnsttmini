package com.emmaneyboy.multdnstt.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.Shapes
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalView
import androidx.core.view.WindowCompat
import android.os.Build
import com.emmaneyboy.multdnstt.data.model.ThemeMode

val Teal = Color(0xFF087F8C)
val TealDeep = Color(0xFF006A70)
val Mint = Color(0xFFB7ECE9)
val Ink = Color(0xFF10171A)
val Graphite = Color(0xFF182126)

private val LightColors = lightColorScheme(
    primary = TealDeep,
    onPrimary = Color.White,
    primaryContainer = Color(0xFFB7ECE9),
    onPrimaryContainer = Color(0xFF002022),
    secondary = Color(0xFF4A6264),
    onSecondary = Color.White,
    secondaryContainer = Color(0xFFCEE8E7),
    onSecondaryContainer = Color(0xFF062021),
    tertiary = Color(0xFF825500),
    onTertiary = Color.White,
    tertiaryContainer = Color(0xFFFFE0A6),
    onTertiaryContainer = Color(0xFF2A1A00),
    surfaceContainerLowest = Color.White,
    surfaceContainerLow = Color.White,
    surfaceContainer = Color.White,
    surfaceContainerHigh = Color(0xFFF0F4F5),
    surfaceContainerHighest = Color(0xFFE8EEF0),
    background = Color(0xFFF5F7F8),
    onBackground = Color(0xFF171D20),
    surface = Color(0xFFFFFFFF),
    onSurface = Color(0xFF171D20),
    surfaceVariant = Color(0xFFE8EEF0),
    onSurfaceVariant = Color(0xFF414B4E),
    outline = Color(0xFF707A7D),
    outlineVariant = Color(0xFFDCE3E5),
    error = Color(0xFFB3261E),
    onError = Color.White,
    errorContainer = Color(0xFFF9DEDC),
    onErrorContainer = Color(0xFF410E0B),
    inverseSurface = Color(0xFF2C3336),
    inverseOnSurface = Color(0xFFECF1F2),
)

private val DarkColors = darkColorScheme(
    primary = Color(0xFF6DD8D1),
    onPrimary = Color(0xFF003739),
    primaryContainer = Color(0xFF004F52),
    onPrimaryContainer = Color(0xFFB7ECE9),
    secondary = Color(0xFFAECAC8),
    onSecondary = Color(0xFF193536),
    secondaryContainer = Color(0xFF304C4D),
    onSecondaryContainer = Color(0xFFCEE8E7),
    tertiary = Color(0xFFEAC17D),
    onTertiary = Color(0xFF422C00),
    tertiaryContainer = Color(0xFF634700),
    onTertiaryContainer = Color(0xFFFFE0A6),
    surfaceContainerLowest = Ink,
    surfaceContainerLow = Graphite,
    surfaceContainer = Graphite,
    surfaceContainerHigh = Color(0xFF202B30),
    surfaceContainerHighest = Color(0xFF273339),
    background = Ink,
    onBackground = Color(0xFFE0E7E8),
    surface = Graphite,
    onSurface = Color(0xFFE0E7E8),
    surfaceVariant = Color(0xFF273339),
    onSurfaceVariant = Color(0xFFBAC6C8),
    outline = Color(0xFF849195),
    outlineVariant = Color(0xFF303D42),
    error = Color(0xFFF2B8B5),
    onError = Color(0xFF601410),
    errorContainer = Color(0xFF8C1D18),
    onErrorContainer = Color(0xFFF9DEDC),
    inverseSurface = Color(0xFFE0E7E8),
    inverseOnSurface = Color(0xFF171D20),
)

private val AppTypography = Typography().let {
    it.copy(
        headlineSmall = it.headlineSmall.copy(fontWeight = FontWeight.SemiBold),
        headlineMedium = it.headlineMedium.copy(fontWeight = FontWeight.SemiBold),
        titleLarge = it.titleLarge.copy(fontWeight = FontWeight.SemiBold),
        titleMedium = it.titleMedium.copy(fontWeight = FontWeight.SemiBold),
        titleSmall = it.titleSmall.copy(fontWeight = FontWeight.SemiBold),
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
    val view = LocalView.current
    if (!view.isInEditMode) {
        SideEffect {
            val activity = view.context as? android.app.Activity ?: return@SideEffect
            WindowCompat.getInsetsController(activity.window, view).isAppearanceLightStatusBars = !dark
        }
    }
    val scheme = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        if (dark) dynamicDarkColorScheme(view.context) else dynamicLightColorScheme(view.context)
    } else {
        if (dark) DarkColors else LightColors
    }

    MaterialTheme(
        colorScheme = scheme,
        typography = AppTypography,
        shapes = AppShapes,
        content = content,
    )
}
