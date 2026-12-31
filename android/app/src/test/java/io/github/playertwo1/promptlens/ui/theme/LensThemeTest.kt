package io.github.playertwo1.promptlens.ui.theme

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Test

/** Confere os papéis de cor e a escala contra a tabela de docs/design/android/README.md e o contrato A1.2. */
class LensThemeTest {

    @Test
    fun darkPaletteMatchesDesignTable() {
        val dark = DarkLensColors
        assertEquals(Color(0xFF0B0B0D), dark.background)
        assertEquals(Color(0xFF111114), dark.navigation)
        assertEquals(Color(0xFF17171C), dark.surface)
        assertEquals(Color(0xFF27272F), dark.divider)
        assertEquals(Color(0xFF63636E), dark.control)
        assertEquals(Color(0xFFF4F4F5), dark.text)
        assertEquals(Color(0xFFA1A1AA), dark.textSecondary)
        assertEquals(Color(0xFFFB923C), dark.accent)
        assertEquals(Color(0xFF0B0B0D), dark.onAccent)
        assertEquals(Color(0xFF34D399), dark.success)
        assertEquals(Color(0xFFFBBF24), dark.approval)
        assertEquals(Color(0xFFF87171), dark.error)
        assertEquals(Color(0xFF70B9FF), dark.activity)
    }

    @Test
    fun lightPaletteMatchesDesignTable() {
        val light = LightLensColors
        assertEquals(Color(0xFFFAFAFA), light.background)
        assertEquals(Color(0xFFF4F4F5), light.navigation)
        assertEquals(Color(0xFFFFFFFF), light.surface)
        assertEquals(Color(0xFFE4E4E7), light.divider)
        assertEquals(Color(0xFF76767F), light.control)
        assertEquals(Color(0xFF18181B), light.text)
        assertEquals(Color(0xFF52525B), light.textSecondary)
        assertEquals(Color(0xFF9A3412), light.accent)
        assertEquals(Color(0xFFFFFFFF), light.onAccent)
        assertEquals(Color(0xFF065F46), light.success)
        assertEquals(Color(0xFF92400E), light.approval)
        assertEquals(Color(0xFFB91C1C), light.error)
        assertEquals(Color(0xFF205CAD), light.activity)
    }

    @Test
    fun materialSchemeUsesBrandAccentAndNeverDynamicColor() {
        val scheme = DarkLensColors.toColorScheme(dark = true)
        assertEquals(DarkLensColors.accent, scheme.primary)
        assertEquals(DarkLensColors.onAccent, scheme.onPrimary)
        assertEquals(DarkLensColors.background, scheme.background)
        assertEquals(DarkLensColors.surface, scheme.surface)
        assertEquals(DarkLensColors.text, scheme.onSurface)
        assertEquals(DarkLensColors.error, scheme.error)
        assertEquals(DarkLensColors.textSecondary, scheme.secondary)
    }

    @Test
    fun shapesMatchContractRadii() {
        assertEquals(RoundedCornerShape(21.dp), DefaultLensShapes.editor)
        assertEquals(RoundedCornerShape(26.dp), DefaultLensShapes.panel)
        assertEquals(RoundedCornerShape(14.dp), DefaultLensShapes.control)
    }

    @Test
    fun typeScaleMatchesContractInSp() {
        val type = DefaultLensType
        assertEquals(28f, type.title.fontSize.value, 0f)
        assertEquals(33f, type.title.lineHeight.value, 0f)
        assertEquals(19f, type.appName.fontSize.value, 0f)
        assertEquals(26f, type.appName.lineHeight.value, 0f)
        assertEquals(17f, type.sectionTitle.fontSize.value, 0f)
        assertEquals(23f, type.sectionTitle.lineHeight.value, 0f)
        assertEquals(18f, type.editor.fontSize.value, 0f)
        assertEquals(27f, type.editor.lineHeight.value, 0f)
        assertEquals(15f, type.body.fontSize.value, 0f)
        assertEquals(22f, type.body.lineHeight.value, 0f)
        assertEquals(15f, type.action.fontSize.value, 0f)
        assertEquals(13f, type.caption.fontSize.value, 0f)
        assertEquals(18f, type.caption.lineHeight.value, 0f)
        assertEquals(13f, type.code.fontSize.value, 0f)
        assertEquals(23f, type.code.lineHeight.value, 0f)
    }
}
