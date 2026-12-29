package io.github.playertwo1.promptlens.ui.components

import android.provider.Settings
import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.IntSize

/** Movimento reduzido do sistema: escala de animação do aparelho igual a zero. */
@Composable
fun rememberSystemReduceMotion(): Boolean {
    val context = LocalContext.current
    return remember(context) {
        Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f
    }
}

/**
 * Tokens de duração e curva para microinterações sutis do PromptLens.
 * Todas as especificações colapsam para [snap] quando o movimento reduzido do sistema está ativo.
 */
object LensMotion {
    const val QUICK_MS = 160
    const val CONTENT_MS = 220
    const val PRESS_MS = 100
    const val PRESS_SCALE = 0.985f

    private val EaseOut = CubicBezierEasing(0.2f, 0f, 0f, 1f)

    fun colorSpec(reduceMotion: Boolean): AnimationSpec<Color> = if (reduceMotion) snap() else tween(durationMillis = QUICK_MS, easing = EaseOut)

    fun contentSizeSpec(reduceMotion: Boolean): FiniteAnimationSpec<IntSize> = if (reduceMotion) snap() else tween(durationMillis = CONTENT_MS, easing = EaseOut)

    fun pressScaleSpec(reduceMotion: Boolean): AnimationSpec<Float> = if (reduceMotion) snap() else tween(durationMillis = PRESS_MS, easing = EaseOut)
}
