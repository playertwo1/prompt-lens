package io.github.playertwo1.promptlens.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.unit.sp
import io.github.playertwo1.promptlens.ui.components.rememberDeviceReduceMotion

enum class ThemeMode { System, Light, Dark }

/** Tema escuro em vigor: a escolha do app vale mais que a do aparelho. */
@Composable
internal fun ThemeMode.isDark(): Boolean = when (this) {
    ThemeMode.System -> isSystemInDarkTheme()
    ThemeMode.Light -> false
    ThemeMode.Dark -> true
}

private val LocalLensColors = staticCompositionLocalOf { LightLensColors }
private val LocalLensType = staticCompositionLocalOf { DefaultLensType }
private val LocalLensShapes = staticCompositionLocalOf { DefaultLensShapes }

/** Movimento reduzido efetivo (Ajustes do app ou escala de animação zerada no aparelho). */
internal val LocalReduceMotion = staticCompositionLocalOf { false }

/** Acesso aos tokens do PromptLens dentro de composables. */
object LensTheme {
    val colors: LensColors
        @Composable @ReadOnlyComposable
        get() = LocalLensColors.current

    val type: LensType
        @Composable @ReadOnlyComposable
        get() = LocalLensType.current

    val shapes: LensShapes
        @Composable @ReadOnlyComposable
        get() = LocalLensShapes.current
}

/**
 * Tema do PromptLens. Cor dinâmica do sistema nunca é usada: a paleta é sempre a da marca.
 */
@Composable
fun PromptLensTheme(
    mode: ThemeMode = ThemeMode.System,
    reduceMotion: Boolean = false,
    content: @Composable () -> Unit,
) {
    val dark = mode.isDark()
    val colors = if (dark) DarkLensColors else LightLensColors
    val effectiveReduceMotion = reduceMotion || rememberDeviceReduceMotion()
    CompositionLocalProvider(
        LocalLensColors provides colors,
        LocalLensType provides DefaultLensType,
        LocalLensShapes provides DefaultLensShapes,
        LocalReduceMotion provides effectiveReduceMotion,
    ) {
        MaterialTheme(
            colorScheme = colors.toColorScheme(dark),
            typography = DefaultLensType.toMaterialTypography(),
            content = content,
        )
    }
}

/** Troca só as cores do trecho. Usado onde o mesmo conteúdo aparece sobre outro fundo, como na lente do resultado. */
@Composable
internal fun LensColorsOverride(colors: LensColors, content: @Composable () -> Unit) {
    CompositionLocalProvider(LocalLensColors provides colors, content = content)
}

internal fun LensColors.toColorScheme(dark: Boolean): ColorScheme {
    val base = if (dark) darkColorScheme() else lightColorScheme()
    return base.copy(
        primary = accent,
        onPrimary = onAccent,
        primaryContainer = surface,
        onPrimaryContainer = text,
        secondary = textSecondary,
        onSecondary = background,
        tertiary = activity,
        onTertiary = background,
        background = background,
        onBackground = text,
        surface = surface,
        onSurface = text,
        surfaceVariant = navigation,
        onSurfaceVariant = textSecondary,
        surfaceContainerLowest = background,
        surfaceContainerLow = navigation,
        surfaceContainer = surface,
        surfaceContainerHigh = surface,
        surfaceContainerHighest = divider,
        outline = control,
        outlineVariant = divider,
        error = error,
        onError = background,
    )
}

private fun LensType.toMaterialTypography() = Typography(
    headlineMedium = title,
    // Títulos de janela e de estado vazio.
    headlineSmall = title.copy(fontSize = 22.sp, lineHeight = 28.sp),
    titleMedium = appName,
    bodyLarge = body,
    bodyMedium = editor,
    bodySmall = caption,
    labelLarge = action,
    labelMedium = code,
)
