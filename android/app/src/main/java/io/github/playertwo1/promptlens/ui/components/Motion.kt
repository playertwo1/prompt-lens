package io.github.playertwo1.promptlens.ui.components

import android.provider.Settings
import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.IntSize
import io.github.playertwo1.promptlens.ui.theme.LocalReduceMotion

/** Movimento reduzido: pedido nos Ajustes do app ou no aparelho. */
@Composable
fun rememberSystemReduceMotion(): Boolean = LocalReduceMotion.current || rememberDeviceReduceMotion()

/** Movimento reduzido do aparelho: escala de animação igual a zero. */
@Composable
fun rememberDeviceReduceMotion(): Boolean {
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

    /** Anel de modos: chega na posição e passa um pouco, como um disco com trava. */
    fun dialSpec(reduceMotion: Boolean): AnimationSpec<Float> = if (reduceMotion) snap() else spring(dampingRatio = 0.64f, stiffness = 120f)

    /** Abertura da íris e raio da lente. */
    fun irisSpec(reduceMotion: Boolean): AnimationSpec<Float> = if (reduceMotion) snap() else spring(dampingRatio = 0.7f, stiffness = 170f)

    /** Indicador da barra de áreas. */
    fun tabSpec(reduceMotion: Boolean): AnimationSpec<Float> = if (reduceMotion) snap() else spring(dampingRatio = 0.69f, stiffness = 210f)
}
