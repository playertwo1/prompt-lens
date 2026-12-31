package io.github.playertwo1.promptlens.ui.components

import android.provider.Settings
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.IntSize
import io.github.playertwo1.promptlens.ui.theme.LocalReduceMotion

/**
 * Movimento reduzido efetivo (Ajustes do app ou aparelho), resolvido uma única vez no tema
 * para evitar leituras repetidas de `Settings.Global` em cada controle.
 */
@Composable
@ReadOnlyComposable
fun rememberSystemReduceMotion(): Boolean = LocalReduceMotion.current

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
    private val SnapFloat: AnimationSpec<Float> = snap()
    private val SnapColor: AnimationSpec<Color> = snap()
    private val SnapSize: FiniteAnimationSpec<IntSize> = snap()
    private val ColorTween: AnimationSpec<Color> = tween(durationMillis = QUICK_MS, easing = EaseOut)
    private val ContentSizeTween: FiniteAnimationSpec<IntSize> = tween(durationMillis = CONTENT_MS, easing = EaseOut)
    private val PressScaleSpring: AnimationSpec<Float> = spring(dampingRatio = 0.72f, stiffness = 700f)
    private val DialSpring: AnimationSpec<Float> = spring(dampingRatio = 0.64f, stiffness = 120f)
    private val IrisSpring: AnimationSpec<Float> = spring(dampingRatio = 0.7f, stiffness = 170f)
    private val TabSpring: AnimationSpec<Float> = spring(dampingRatio = 0.69f, stiffness = 210f)
    private val NavEnter: EnterTransition = fadeIn(tween(durationMillis = CONTENT_MS, easing = EaseOut)) +
        scaleIn(tween(durationMillis = CONTENT_MS, easing = EaseOut), initialScale = PRESS_SCALE)
    private val NavExit: ExitTransition = fadeOut(tween(durationMillis = QUICK_MS, easing = EaseOut))

    fun colorSpec(reduceMotion: Boolean): AnimationSpec<Color> = if (reduceMotion) SnapColor else ColorTween

    fun contentSizeSpec(reduceMotion: Boolean): FiniteAnimationSpec<IntSize> = if (reduceMotion) SnapSize else ContentSizeTween

    /** Retorno tátil interrompível por mola curta para botões e chips. */
    fun pressScaleSpec(reduceMotion: Boolean): AnimationSpec<Float> = if (reduceMotion) SnapFloat else PressScaleSpring

    /** Anel de modos: chega na posição e passa um pouco, como um disco com trava. */
    fun dialSpec(reduceMotion: Boolean): AnimationSpec<Float> = if (reduceMotion) SnapFloat else DialSpring

    /** Abertura da íris e raio da lente. */
    fun irisSpec(reduceMotion: Boolean): AnimationSpec<Float> = if (reduceMotion) SnapFloat else IrisSpring

    /** Indicador da barra de áreas. */
    fun tabSpec(reduceMotion: Boolean): AnimationSpec<Float> = if (reduceMotion) SnapFloat else TabSpring

    /** Transição de entrada entre telas do grafo principal. */
    fun navEnterTransition(reduceMotion: Boolean): EnterTransition = if (reduceMotion) EnterTransition.None else NavEnter

    /** Transição de saída entre telas do grafo principal. */
    fun navExitTransition(reduceMotion: Boolean): ExitTransition = if (reduceMotion) ExitTransition.None else NavExit
}
