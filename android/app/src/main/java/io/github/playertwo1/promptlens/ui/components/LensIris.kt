package io.github.playertwo1.promptlens.ui.components

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.ui.theme.LensBrand
import kotlin.math.PI
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.sin
import kotlin.math.sqrt

internal const val IRIS_BLADES = 6
private const val BLADE_SWEEP = 360f / IRIS_BLADES

/**
 * Lâmina da íris, com o centro na origem. [inner] e [innerNext] são dois vértices do furo hexagonal;
 * [outer] e [outerNext] ficam no aro.
 */
internal data class IrisBlade(val inner: Offset, val innerNext: Offset, val outer: Offset, val outerNext: Offset)

private fun irisVertexInner(open: Float, baseRad: Float, sweepRad: Float, index: Int): Offset {
    val angle = baseRad + index * sweepRad
    return Offset(open * cos(angle), open * sin(angle))
}

private fun irisVertexOuter(inner: Offset, reach: Float, baseRad: Float, sweepRad: Float, index: Int): Offset {
    val next = baseRad + (index + 1) * sweepRad
    return inner + Offset(reach * cos(next), reach * sin(next))
}

/**
 * Itera pelas 6 lâminas de uma íris sem alocar listas intermediárias por quadro de animação.
 * Os vértices seguem exatamente a geometria de [irisBlades].
 */
private inline fun forEachIrisBlade(
    radius: Float,
    hole: Float,
    rotation: Float,
    action: (index: Int, inner: Offset, innerNext: Offset, outer: Offset, outerNext: Offset) -> Unit,
) {
    val open = hole.coerceIn(0f, radius)
    // Distância do vértice até o aro, na direção do lado seguinte do hexágono.
    val reach = -open / 2 + sqrt(max(0f, radius * radius - 0.75f * open * open))
    val sweepRad = BLADE_SWEEP.toRadians()
    val baseRad = rotation.toRadians()

    val firstInner = irisVertexInner(open, baseRad, sweepRad, 0)
    val firstOuter = irisVertexOuter(firstInner, reach, baseRad, sweepRad, 0)
    var curInner = firstInner
    var curOuter = firstOuter
    for (index in 0 until IRIS_BLADES) {
        val nextInner = if (index + 1 < IRIS_BLADES) irisVertexInner(open, baseRad, sweepRad, index + 1) else firstInner
        val nextOuter = if (index + 1 < IRIS_BLADES) irisVertexOuter(nextInner, reach, baseRad, sweepRad, index + 1) else firstOuter
        action(index, curInner, nextInner, curOuter, nextOuter)
        curInner = nextInner
        curOuter = nextOuter
    }
}

/** Lâminas de uma íris de raio [radius] com furo de raio [hole] (até o vértice) girado [rotation] graus. */
internal fun irisBlades(radius: Float, hole: Float, rotation: Float): List<IrisBlade> = buildList(IRIS_BLADES) {
    forEachIrisBlade(radius, hole, rotation) { _, inner, innerNext, outer, outerNext ->
        add(IrisBlade(inner, innerNext, outer, outerNext))
    }
}

internal fun Float.toRadians(): Float = this * PI.toFloat() / 180f

internal fun Offset.angleDegrees(): Float = atan2(y, x) * 180f / PI.toFloat()

/** Desenha a íris centrada na área de desenho. [path] é reaproveitado entre quadros. */
internal fun DrawScope.drawIris(radius: Float, hole: Float, rotation: Float, path: Path) {
    forEachIrisBlade(radius, hole, rotation) { index, inner, innerNext, _, outerNext ->
        drawBlade(index, inner, innerNext, outerNext, radius, path)
    }
}

/** Íris com uma cor por lâmina ([colorOf]) e uma fresta de [gap] px entre elas, para cada lâmina contar sozinha. */
internal fun DrawScope.drawIris(radius: Float, hole: Float, rotation: Float, path: Path, gap: Float, colorOf: (Int) -> Color) {
    val insetRadius = radius - gap
    forEachIrisBlade(insetRadius, hole, rotation) { index, inner, innerNext, outer, outerNext ->
        // Afasta a lâmina do centro na direção do próprio meio.
        val middle = (inner + innerNext + outer + outerNext) / 4f
        val shift = middle / middle.getDistance() * gap
        translate(shift.x, shift.y) {
            bladePath(inner, innerNext, outerNext, insetRadius, path)
            drawPath(path, colorOf(index))
        }
    }
}

private fun DrawScope.drawBlade(
    index: Int,
    inner: Offset,
    innerNext: Offset,
    outerNext: Offset,
    radius: Float,
    path: Path,
) {
    bladePath(inner, innerNext, outerNext, radius, path)
    val color = LensBrand.Blades[index % LensBrand.Blades.size]
    drawPath(path, color)
    // O contorno na mesma cor fecha a fresta que a suavização deixa entre lâminas vizinhas.
    drawPath(path, color, style = Stroke(width = 1f))
}

private fun DrawScope.bladePath(
    inner: Offset,
    innerNext: Offset,
    outerNext: Offset,
    radius: Float,
    path: Path,
) {
    path.rewind()
    path.moveTo(center.x + inner.x, center.y + inner.y)
    path.lineTo(center.x + innerNext.x, center.y + innerNext.y)
    path.lineTo(center.x + outerNext.x, center.y + outerNext.y)
    path.arcTo(Rect(center, radius), outerNext.angleDegrees(), -BLADE_SWEEP, forceMoveTo = false)
    path.close()
}

/** Quanto uma lâmina saiu do lugar: deslocamento em partes do raio e giro em graus. */
internal data class BladeSlip(val x: Float, val y: Float, val degrees: Float)

/** Lâminas soltas da íris quebrada, com [progress] de 0 (inteira) a 1 (solta). As outras não se movem. */
internal fun bladeSlip(index: Int, progress: Float): BladeSlip = when (index) {
    2 -> BladeSlip(0.16f * progress, 0.2f * progress, 14f * progress)
    4 -> BladeSlip(-0.06f * progress, 0.04f * progress, -4f * progress)
    else -> BladeSlip(0f, 0f, 0f)
}

/** Íris com duas lâminas soltas: elas caem do lugar quando a falha aparece. É só desenho; o texto ao lado explica. */
@Composable
internal fun LensBrokenIris(size: Dp, modifier: Modifier = Modifier) {
    val spec = LensMotion.dialSpec(rememberSystemReduceMotion())
    val fall = remember { Animatable(0f) }
    LaunchedEffect(Unit) { fall.animateTo(1f, spec) }
    val path = remember { Path() }
    Canvas(modifier.size(size).clearAndSetSemantics {}) {
        // Folga para a lâmina solta não sair da área do desenho.
        val radius = this.size.minDimension / 2 * BROKEN_FIT
        forEachIrisBlade(radius, radius * BROKEN_HOLE, BROKEN_TURN) { index, inner, innerNext, _, outerNext ->
            val slip = bladeSlip(index, fall.value)
            withTransform({
                translate(slip.x * radius, slip.y * radius)
                rotate(slip.degrees, center)
            }) { drawBlade(index, inner, innerNext, outerNext, radius, path) }
        }
    }
}

private const val BROKEN_FIT = 0.86f
private const val BROKEN_HOLE = 0.47f
private const val BROKEN_TURN = 14f

/** Íris girando e respirando enquanto a melhoria roda. Com movimento reduzido, fica parada e meio fechada. */
@Composable
internal fun LensWorkingIris(description: String, modifier: Modifier = Modifier, size: Dp = 216.dp) {
    val label = Modifier.semantics {
        contentDescription = description
        progressBarRangeInfo = ProgressBarRangeInfo.Indeterminate
    }
    Box(modifier = modifier.size(size).then(label), contentAlignment = Alignment.Center) {
        val path = remember { Path() }
        if (rememberSystemReduceMotion()) {
            Canvas(Modifier.size(size)) { drawIris(this.size.minDimension / 2, this.size.minDimension * WORKING_HOLE, 20f, path) }
        } else {
            val transition = rememberInfiniteTransition(label = "working_iris")
            val turn by transition.animateFloat(
                initialValue = 0f,
                targetValue = 360f,
                animationSpec = infiniteRepeatable(tween(durationMillis = 6_000, easing = LinearEasing)),
                label = "working_iris_turn",
            )
            val hole by transition.animateFloat(
                initialValue = 0.06f,
                targetValue = 0.2f,
                animationSpec = infiniteRepeatable(tween(durationMillis = 700), RepeatMode.Reverse),
                label = "working_iris_hole",
            )
            Canvas(Modifier.size(size)) { drawIris(this.size.minDimension / 2, this.size.minDimension * hole, turn, path) }
        }
    }
}

private const val WORKING_HOLE = 0.13f
