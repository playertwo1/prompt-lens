package io.github.playertwo1.promptlens.ui.swarm

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.swarm.SwarmRun
import io.github.playertwo1.promptlens.swarm.SwarmTaskStatus
import io.github.playertwo1.promptlens.ui.components.LensMotion
import io.github.playertwo1.promptlens.ui.components.drawIris
import io.github.playertwo1.promptlens.ui.components.rememberSystemReduceMotion
import io.github.playertwo1.promptlens.ui.components.toRadians
import io.github.playertwo1.promptlens.ui.theme.LensBrand
import io.github.playertwo1.promptlens.ui.theme.LensColors
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlin.math.cos
import kotlin.math.sin

internal val OrbitSize = 240.dp
internal val OrbitNodeRadius = 13.dp
internal val OrbitIrisRadius = 44.dp
private val InnerRing = 74.dp
private val OuterRing = 104.dp
private const val ONE_RING_MAX = 3
private const val TURN_MS = 48_000

/** Lugar de um agente em volta da íris, em dp a partir do centro. Os dois anéis giram em sentidos opostos. */
internal fun orbitSpot(index: Int, count: Int, turn: Float): Offset {
    val single = count <= ONE_RING_MAX
    val outer = single || index % 2 == 1
    val onRing = if (single) count else (count + 1 - index % 2) / 2
    val place = if (single) index else index / 2
    val radius = if (outer) OuterRing.value else InnerRing.value
    // O anel de fora começa entre os agentes de dentro, para os fios não passarem por cima deles.
    val start = if (outer && !single) 180f / onRing - 90f else -90f
    val angle = (start + 360f * place / onRing + if (outer) turn else -turn).toRadians()
    return Offset(radius * cos(angle), radius * sin(angle))
}

private class OrbitNode(val letter: String, val status: SwarmTaskStatus)

/** Percentual no furo da íris, que se abre com o avanço. O arco em volta dá a medida exata. */
@Composable
internal fun SwarmProgressIris(fraction: Float, size: Dp, modifier: Modifier = Modifier) {
    val colors = LensTheme.colors
    val shown by animateFloatAsState(
        targetValue = fraction.coerceIn(0f, 1f),
        animationSpec = LensMotion.irisSpec(rememberSystemReduceMotion()),
        label = "swarm_progress",
    )
    val description = stringResource(R.string.swarm_run_progress, (fraction * 100).toInt())
    val path = remember { Path() }
    // O texto acompanha a íris, não a fonte: quem precisa do número maior tem a contagem ao lado.
    val textSize = with(LocalDensity.current) { (size * TEXT_SHARE).toSp() }
    Box(modifier.size(size).clearAndSetSemantics { contentDescription = description }, contentAlignment = Alignment.Center) {
        Canvas(Modifier.fillMaxSize()) {
            val stroke = Stroke(width = 3.dp.toPx(), cap = StrokeCap.Round)
            val inset = stroke.width / 2
            val arc = Size(this.size.width - stroke.width, this.size.height - stroke.width)
            drawArc(colors.divider, 0f, 360f, false, Offset(inset, inset), arc, style = stroke)
            drawArc(colors.accent, -90f, 360f * shown.coerceIn(0f, 1f), false, Offset(inset, inset), arc, style = stroke)
            val radius = this.size.minDimension / 2 - 6.dp.toPx()
            drawIris(radius, radius * (HOLE_MIN + HOLE_GROWS * shown), shown * 120f, path)
        }
        Text(
            text = "${(fraction * 100).toInt()}%",
            style = LensTheme.type.appName.copy(fontSize = textSize, lineHeight = textSize),
            color = colors.text,
        )
    }
}

private const val TEXT_SHARE = 0.17f
private const val HOLE_MIN = 0.68f
private const val HOLE_GROWS = 0.16f

/** Execução em andamento: a íris no centro e cada agente em órbita, ligado a ela por um fio. */
@Composable
internal fun SwarmOrbit(run: SwarmRun, fraction: Float, modifier: Modifier = Modifier) {
    val colors = LensTheme.colors
    val nodes = run.plan.tasks.map { OrbitNode(stringResource(it.role.label).take(1).uppercase(), taskStatus(run, it.id)) }
    val moving = runState(run) == RunState.Running && !rememberSystemReduceMotion()
    val turn = rememberLoop(moving, TURN_MS)
    val pulse = rememberLoop(moving, durationMillis = 1_600)
    val measurer = rememberTextMeasurer()
    val style = LensTheme.type.action.copy(fontSize = fixedSp(NODE_TEXT_DP))
    Box(modifier.fillMaxWidth().height(OrbitSize), contentAlignment = Alignment.Center) {
        // O estado de cada agente está na lista logo abaixo, então o desenho não é lido.
        Canvas(Modifier.size(OrbitSize).clearAndSetSemantics {}) {
            listOf(InnerRing, OuterRing).take(if (nodes.size <= ONE_RING_MAX) 0 else 2).forEach {
                drawCircle(colors.divider, it.toPx(), style = Stroke(1.dp.toPx()))
            }
            if (nodes.size <= ONE_RING_MAX) drawCircle(colors.divider, OuterRing.toPx(), style = Stroke(1.dp.toPx()))
            val spots = nodes.indices.map { center + orbitSpot(it, nodes.size, turn.value * 360f) * density }
            nodes.forEachIndexed { index, node -> drawWire(spots[index], node.status, pulse.value, colors) }
            nodes.forEachIndexed { index, node -> drawAgent(spots[index], node, measurer, style, colors) }
        }
        SwarmProgressIris(fraction, OrbitIrisRadius * 2)
    }
}

/** Uma barra por agente, na ordem do plano. */
@Composable
internal fun SwarmStepBars(run: SwarmRun, modifier: Modifier = Modifier) {
    val colors = LensTheme.colors
    Row(modifier.fillMaxWidth().clearAndSetSemantics {}, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        run.plan.tasks.forEach { task ->
            Box(Modifier.weight(1f).height(4.dp).background(statusColor(taskStatus(run, task.id), colors), CircleShape))
        }
    }
}

private const val NODE_TEXT_DP = 12f

/** Tamanho que não cresce com a fonte do aparelho, para letras dentro de um desenho de medida fixa. */
@Composable
internal fun fixedSp(dp: Float): TextUnit = with(LocalDensity.current) { dp.dp.toSp() }

/** De 0 a 1 sem parar; parado em 0 quando [moving] é falso. */
@Composable
internal fun rememberLoop(moving: Boolean, durationMillis: Int): State<Float> {
    if (!moving) return remember { mutableFloatStateOf(0f) }
    return rememberInfiniteTransition(label = "loop").animateFloat(
        initialValue = 0f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(tween(durationMillis, easing = LinearEasing)),
        label = "loop_value",
    )
}

private fun statusColor(status: SwarmTaskStatus, colors: LensColors): Color = when (status) {
    SwarmTaskStatus.Running -> LensBrand.Orange
    SwarmTaskStatus.Completed -> colors.success
    SwarmTaskStatus.Failed -> colors.error
    SwarmTaskStatus.Uncertain, SwarmTaskStatus.Blocked -> colors.approval
    else -> colors.control
}

private fun DrawScope.drawWire(spot: Offset, status: SwarmTaskStatus, pulse: Float, colors: LensColors) {
    val out = spot - center
    val from = center + out * ((OrbitIrisRadius.toPx() + 2.dp.toPx()) / out.getDistance())
    val running = status == SwarmTaskStatus.Running
    drawLine(if (running) colors.accent else colors.divider, from, spot, strokeWidth = (if (running) 2.dp else 1.dp).toPx())
    // O trabalho corre do agente para o centro.
    if (running && pulse > 0f) drawCircle(colors.accent, 3.dp.toPx(), spot + (from - spot) * pulse)
}

private fun DrawScope.drawAgent(spot: Offset, node: OrbitNode, measurer: TextMeasurer, style: TextStyle, colors: LensColors) {
    val radius = OrbitNodeRadius.toPx()
    val running = node.status == SwarmTaskStatus.Running
    drawCircle(if (running) LensBrand.Orange else colors.surface, radius, spot)
    if (!running) drawCircle(statusColor(node.status, colors), radius, spot, style = Stroke(1.5.dp.toPx()))
    drawCentered(measurer, node.letter, style, if (running) LensBrand.Ink else colors.text, spot)
}

internal fun DrawScope.drawCentered(measurer: TextMeasurer, text: String, style: TextStyle, color: Color, spot: Offset) {
    val layout = measurer.measure(text, style)
    drawText(layout, color, spot - Offset(layout.size.width / 2f, layout.size.height / 2f))
}
