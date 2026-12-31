package io.github.playertwo1.promptlens.overlay

import kotlin.math.cos
import kotlin.math.max
import kotlin.math.roundToInt
import kotlin.math.sin

/** Atalhos que saem da lente quando ela é segurada, de cima para baixo. */
enum class OverlayPetal { Improve, Agent, OpenApp }

/** Janela das pétalas e onde a lente fica dentro dela, tudo em pixels. */
data class PetalWindow(val x: Int, val y: Int, val width: Int, val height: Int, val lensX: Int, val lensY: Int)

/** Geometria das pétalas: um leque aberto para o centro da tela, sem tipos do Android. */
object PetalGeometry {
    const val PETAL_DP = 76

    /** Distância entre o centro da lente e o de cada pétala, em dp. */
    const val REACH_DP = 104
    private const val STEP = 52f

    /**
     * Centro da pétala [index] em relação ao centro da lente, com o leque aberto em [progress] (0 a 1).
     * As pétalas saem para o lado oposto ao da borda em que a lente está.
     */
    fun offset(index: Int, side: LensSide, reachPx: Float, progress: Float): Pair<Float, Float> {
        val degrees = (index - (OverlayPetal.entries.size - 1) / 2f) * STEP
        val angle = Math.toRadians(degrees.toDouble())
        val x = (cos(angle) * reachPx * progress).toFloat()
        return (if (side == LensSide.Left) x else -x) to (sin(angle) * reachPx * progress).toFloat()
    }

    /** Janela que contém a lente em [lensX], [lensY] e o leque todo, sem sair da área útil. */
    fun window(lensX: Int, lensY: Int, side: LensSide, usable: Area, lensPx: Int, petalPx: Int, reachPx: Int): PetalWindow {
        val width = lensPx / 2 + reachPx + petalPx / 2
        val vertical = offset(OverlayPetal.entries.lastIndex, side, reachPx.toFloat(), 1f).second.roundToInt()
        val height = max(lensPx, 2 * vertical + petalPx)
        val x = if (side == LensSide.Left) lensX else lensX + lensPx - width
        // Perto do topo ou da base o leque desliza para caber, e a lente vai junto dentro da janela.
        val y = (lensY + lensPx / 2 - height / 2).coerceIn(usable.top, max(usable.top, usable.bottom - height))
        return PetalWindow(x, y, width, height, lensX - x, (lensY - y).coerceIn(0, height - lensPx))
    }
}
