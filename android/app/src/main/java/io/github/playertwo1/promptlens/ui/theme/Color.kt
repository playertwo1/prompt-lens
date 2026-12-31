package io.github.playertwo1.promptlens.ui.theme

import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color

/** Cores fixas da marca, iguais nos dois temas: a íris, o botão principal e a lente do resultado. */
object LensBrand {
    val Orange = Color(0xFFFB923C)
    val Ink = Color(0xFF0B0B0D)
    val Glow = Color(0xFFFFD9B5)

    /** Tons das lâminas, da mais clara para a mais escura. */
    val Blades = listOf(Orange, Color(0xFFEF8529), Color(0xFFE07419))
}

/** Papéis de cor do PromptLens. Os valores seguem a tabela de DESIGN e docs/design/android/README.md. */
@Immutable
data class LensColors(
    val background: Color,
    val navigation: Color,
    val surface: Color,
    val divider: Color,
    val control: Color,
    val text: Color,
    val textSecondary: Color,
    val accent: Color,
    val onAccent: Color,
    val success: Color,
    val approval: Color,
    val error: Color,
    val activity: Color,
)

val DarkLensColors = LensColors(
    background = Color(0xFF0B0B0D),
    navigation = Color(0xFF111114),
    surface = Color(0xFF17171C),
    divider = Color(0xFF27272F),
    control = Color(0xFF63636E),
    text = Color(0xFFF4F4F5),
    textSecondary = Color(0xFFA1A1AA),
    accent = Color(0xFFFB923C),
    onAccent = Color(0xFF0B0B0D),
    success = Color(0xFF34D399),
    approval = Color(0xFFFBBF24),
    error = Color(0xFFF87171),
    activity = Color(0xFF70B9FF),
)

val LightLensColors = LensColors(
    background = Color(0xFFFAFAFA),
    navigation = Color(0xFFF4F4F5),
    surface = Color(0xFFFFFFFF),
    divider = Color(0xFFE4E4E7),
    control = Color(0xFF76767F),
    text = Color(0xFF18181B),
    textSecondary = Color(0xFF52525B),
    accent = Color(0xFF9A3412),
    onAccent = Color(0xFFFFFFFF),
    success = Color(0xFF065F46),
    approval = Color(0xFF92400E),
    error = Color(0xFFB91C1C),
    activity = Color(0xFF205CAD),
)
