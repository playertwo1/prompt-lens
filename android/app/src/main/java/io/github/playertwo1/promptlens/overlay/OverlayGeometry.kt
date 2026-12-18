package io.github.playertwo1.promptlens.overlay

import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** Retângulo em pixels de tela. Sem tipos do Android: a geometria roda na JVM. */
data class Area(val left: Int, val top: Int, val right: Int, val bottom: Int) {
    val width: Int get() = right - left
    val height: Int get() = bottom - top
}

/** Recortes e barras do sistema que reduzem a área útil. */
data class SafeInsets(val left: Int = 0, val top: Int = 0, val right: Int = 0, val bottom: Int = 0)

enum class LensSide { Left, Right }

/** Posição salva da lente: lado e fração vertical (0 = topo, 1 = base) do trecho livre. */
data class LensAnchor(val side: LensSide, val fraction: Float) {
    companion object {
        val Default = LensAnchor(LensSide.Right, 0.35f)
    }
}

/** Direções das ações de reposicionamento para TalkBack. */
enum class MoveDirection { Left, Right, Up, Down }

object OverlayGeometry {
    /** Tamanho da lente recolhida, em dp. Alvo tocável mínimo é 48 dp. */
    const val LENS_DP = 56

    /** Largura máxima do painel expandido, em dp. */
    const val PANEL_MAX_WIDTH_DP = 420

    /** Passo de fração para as ações de mover para cima ou para baixo. */
    const val MOVE_STEP = 0.1f

    /** Área útil: tela menos barras e recortes. Nunca negativa. */
    fun usableArea(screen: Area, safe: SafeInsets): Area {
        val left = screen.left + safe.left
        val top = screen.top + safe.top
        val right = max(left, screen.right - safe.right)
        val bottom = max(top, screen.bottom - safe.bottom)
        return Area(left, top, right, bottom)
    }

    /** Posição (x, y) da lente recolhida encaixada no lado e na fração salvos. */
    fun lensPosition(anchor: LensAnchor, usable: Area, lensPx: Int, marginPx: Int): Pair<Int, Int> {
        val x = when (anchor.side) {
            LensSide.Left -> usable.left + marginPx
            LensSide.Right -> usable.right - lensPx - marginPx
        }
        return x.coerceIn(usable.left, max(usable.left, usable.right - lensPx)) to
            yForFraction(anchor.fraction, usable, lensPx)
    }

    /** Converte fração em coordenada y, mantendo a lente dentro da área útil. */
    fun yForFraction(fraction: Float, usable: Area, lensPx: Int): Int {
        val range = max(0, usable.height - lensPx)
        val f = fraction.coerceIn(0f, 1f)
        return usable.top + (f * range).roundToInt()
    }

    /** Fração vertical correspondente a [y]. Inverso de [yForFraction]. */
    fun fractionFor(y: Int, usable: Area, lensPx: Int): Float {
        val range = max(0, usable.height - lensPx)
        if (range == 0) return 0f
        return ((y - usable.top).toFloat() / range).coerceIn(0f, 1f)
    }

    /** Lado mais próximo do centro da lente. Empate vai para a direita. */
    fun sideFor(x: Int, lensPx: Int, usable: Area): LensSide {
        val center = x + lensPx / 2
        return if (center < usable.left + usable.width / 2) LensSide.Left else LensSide.Right
    }

    /** Mantém a lente inteira dentro da área útil durante o arrasto. */
    fun clampPosition(x: Int, y: Int, usable: Area, lensPx: Int): Pair<Int, Int> {
        val maxX = max(usable.left, usable.right - lensPx)
        val maxY = max(usable.top, usable.bottom - lensPx)
        return x.coerceIn(usable.left, maxX) to y.coerceIn(usable.top, maxY)
    }

    /** Ponto de encaixe final para uma posição solta: lado mais próximo e fração atual. */
    fun anchorFor(x: Int, y: Int, usable: Area, lensPx: Int): LensAnchor {
        val (cx, cy) = clampPosition(x, y, usable, lensPx)
        return LensAnchor(sideFor(cx, lensPx, usable), fractionFor(cy, usable, lensPx))
    }

    /** Arrasto só começa depois do touchSlop; abaixo disso é toque. */
    fun isDrag(totalDx: Float, totalDy: Float, touchSlopPx: Float): Boolean =
        hypot(totalDx, totalDy) > touchSlopPx

    /** Largura do painel: até 420 dp e dentro da área útil com margem dos dois lados. */
    fun panelWidthPx(usable: Area, maxWidthPx: Int, marginPx: Int): Int {
        val available = usable.width - 2 * marginPx
        return max(0, min(maxWidthPx, available))
    }

    /** Ação de acessibilidade: troca de lado ou passo vertical, sempre limitado a 0..1. */
    fun moveAnchor(anchor: LensAnchor, direction: MoveDirection): LensAnchor = when (direction) {
        MoveDirection.Left -> anchor.copy(side = LensSide.Left)
        MoveDirection.Right -> anchor.copy(side = LensSide.Right)
        MoveDirection.Up -> anchor.copy(fraction = (anchor.fraction - MOVE_STEP).coerceIn(0f, 1f))
        MoveDirection.Down -> anchor.copy(fraction = (anchor.fraction + MOVE_STEP).coerceIn(0f, 1f))
    }
}
