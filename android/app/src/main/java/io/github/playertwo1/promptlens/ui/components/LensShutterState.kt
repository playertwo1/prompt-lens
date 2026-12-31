package io.github.playertwo1.promptlens.ui.components

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Path
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import kotlin.math.hypot

/** Obturador que cobre a tela inteira na passagem do editor para o resultado. */
@Stable
internal class LensShutterState(private val scope: CoroutineScope, private val reduceMotion: Boolean) {
    private val open = Animatable(1f)

    /** 1 = aberto (nada na tela), 0 = fechado. */
    val aperture: Float get() = open.value

    /**
     * Fecha, executa [atClosed] e abre. A abertura roda no escopo da casca do app porque [atClosed]
     * costuma trocar de tela e cancelar quem chamou. Se o chamador for cancelado antes de fechar,
     * [atClosed] não roda e o obturador abre de novo.
     */
    suspend fun cross(atClosed: () -> Unit) {
        if (reduceMotion) {
            atClosed()
            return
        }
        try {
            open.animateTo(0f, tween(durationMillis = CLOSE_MS, easing = FastOutSlowInEasing))
            atClosed()
        } finally {
            scope.launch { open.animateTo(1f, tween(durationMillis = OPEN_MS, delayMillis = HOLD_MS, easing = FastOutSlowInEasing)) }
        }
    }

    private companion object {
        const val CLOSE_MS = 320
        const val HOLD_MS = 60
        const val OPEN_MS = 520
    }
}

@Composable
internal fun LensShutter(state: LensShutterState, modifier: Modifier = Modifier) {
    val visible by remember(state) { derivedStateOf { state.aperture < 1f } }
    if (!visible) return
    val path = remember { Path() }
    Canvas(modifier.fillMaxSize()) {
        // No aberto total o hexágono inteiro fica fora da tela, então os cantos somem sem salto.
        val clear = hypot(size.width, size.height) / 2 * HEXAGON_COVER
        drawIris(radius = clear * 1.5f, hole = clear * state.aperture, rotation = (1f - state.aperture) * 75f, path = path)
    }
}

/** Razão entre o vértice e o meio do lado de um hexágono, com folga. */
private const val HEXAGON_COVER = 1.18f
