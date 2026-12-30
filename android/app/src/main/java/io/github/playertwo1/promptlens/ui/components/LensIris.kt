package io.github.playertwo1.promptlens.ui.components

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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.ProgressBarRangeInfo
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

/** Lâminas de uma íris de raio [radius] com furo de raio [hole] (até o vértice) girado [rotation] graus. */
internal fun irisBlades(radius: Float, hole: Float, rotation: Float): List<IrisBlade> {
    val open = hole.coerceIn(0f, radius)
    // Distância do vértice até o aro, na direção do lado seguinte do hexágono.
    val reach = -open / 2 + sqrt(max(0f, radius * radius - 0.75f * open * open))
    val points = List(IRIS_BLADES) { index ->
        val angle = (rotation + index * BLADE_SWEEP).toRadians()
        val next = angle + BLADE_SWEEP.toRadians()
        val inner = Offset(open * cos(angle), open * sin(angle))
        inner to inner + Offset(reach * cos(next), reach * sin(next))
    }
    return points.mapIndexed { index, (inner, outer) ->
        val (innerNext, outerNext) = points[(index + 1) % IRIS_BLADES]
        IrisBlade(inner, innerNext, outer, outerNext)
    }
}

internal fun Float.toRadians(): Float = this * PI.toFloat() / 180f

internal fun Offset.angleDegrees(): Float = atan2(y, x) * 180f / PI.toFloat()

/** Desenha a íris centrada na área de desenho. [path] é reaproveitado entre quadros. */
internal fun DrawScope.drawIris(radius: Float, hole: Float, rotation: Float, path: Path) {
    val rim = Rect(center, radius)
    irisBlades(radius, hole, rotation).forEachIndexed { index, blade ->
        path.rewind()
        path.moveTo(center.x + blade.inner.x, center.y + blade.inner.y)
        path.lineTo(center.x + blade.innerNext.x, center.y + blade.innerNext.y)
        path.lineTo(center.x + blade.outerNext.x, center.y + blade.outerNext.y)
        path.arcTo(rim, blade.outerNext.angleDegrees(), -BLADE_SWEEP, forceMoveTo = false)
        path.close()
        val color = LensBrand.Blades[index % LensBrand.Blades.size]
        drawPath(path, color)
        // O contorno na mesma cor fecha a fresta que a suavização deixa entre lâminas vizinhas.
        drawPath(path, color, style = Stroke(width = 1f))
    }
}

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
