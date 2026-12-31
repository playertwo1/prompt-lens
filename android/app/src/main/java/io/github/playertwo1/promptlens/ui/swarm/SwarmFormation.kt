package io.github.playertwo1.promptlens.ui.swarm

import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.animateOffsetAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.core.SwarmTemplateId
import io.github.playertwo1.promptlens.swarm.SwarmRole
import io.github.playertwo1.promptlens.ui.components.LensMotion
import io.github.playertwo1.promptlens.ui.components.rememberSystemReduceMotion
import io.github.playertwo1.promptlens.ui.theme.LensBrand
import io.github.playertwo1.promptlens.ui.theme.LensTheme

internal const val FORMATION_NODES = 5

/** Meia largura e meia altura do desenho, na medida dos pontos de [Formation]. */
internal val FormationReach = Offset(160f, 100f)

/**
 * Desenho de um modo: o primeiro ponto é o pedido e os outros são agentes, com o papel de cada um
 * (nulo é a saída aprovada). [links] são pares de pontos ligados, do menor para o maior.
 */
internal enum class Formation(val spots: List<Offset>, val links: Set<Pair<Int, Int>>, val roles: List<SwarmRole?>) {
    Parallel(
        listOf(Offset(-140f, 0f), Offset(0f, -78f), Offset(0f, 0f), Offset(0f, 78f), Offset(140f, 0f)),
        setOf(0 to 1, 0 to 2, 0 to 3, 1 to 4, 2 to 4, 3 to 4),
        listOf(SwarmRole.Worker, SwarmRole.Worker, SwarmRole.Worker, SwarmRole.Integrator),
    ),
    Boost(
        listOf(Offset(-140f, 0f), Offset(-40f, 0f), Offset(46f, -76f), Offset(46f, 76f), Offset(140f, 0f)),
        setOf(0 to 1, 1 to 2, 2 to 3, 1 to 3, 1 to 4),
        listOf(SwarmRole.Candidate, SwarmRole.Challenger, SwarmRole.Verifier, null),
    ),
    Teamwork(
        listOf(Offset(-140f, 60f), Offset(-70f, -50f), Offset(0f, 60f), Offset(70f, -50f), Offset(140f, 60f)),
        setOf(0 to 1, 1 to 2, 2 to 3, 3 to 4),
        listOf(SwarmRole.Executor, SwarmRole.Reviewer, SwarmRole.Executor, SwarmRole.Reviewer),
    ),
    Debate(
        listOf(Offset(-140f, 78f), Offset(-92f, -62f), Offset(92f, -62f), Offset(0f, 80f), Offset(0f, -4f)),
        setOf(0 to 4, 1 to 2, 2 to 3, 1 to 3, 1 to 4, 2 to 4, 3 to 4),
        listOf(SwarmRole.Debater, SwarmRole.Debater, SwarmRole.Debater, SwarmRole.Arbiter),
    ),
}

/** O desenho segue a coordenação que o modelo de prompt descreve. */
internal val SwarmTemplateId.formation: Formation
    get() = when (this) {
        SwarmTemplateId.SwarmParallelImpl,
        SwarmTemplateId.SwarmCrossModel,
        SwarmTemplateId.SwarmTestRepair,
        SwarmTemplateId.Subagents,
        -> Formation.Parallel
        SwarmTemplateId.SwarmInvestigation -> Formation.Debate
        SwarmTemplateId.Boost -> Formation.Boost
        SwarmTemplateId.Teamwork -> Formation.Teamwork
    }

/** Diagrama do modo. Ao trocar, os mesmos pontos correm para a nova formação, um pouco depois do outro. */
@Composable
internal fun SwarmFormation(formation: Formation, modifier: Modifier = Modifier) {
    val colors = LensTheme.colors
    val reduceMotion = rememberSystemReduceMotion()
    val spots = formation.spots.mapIndexed { index, spot ->
        animateOffsetAsState(
            targetValue = spot,
            animationSpec = if (reduceMotion) snap() else spring(dampingRatio = 0.62f, stiffness = Spring.StiffnessLow - index * 26f),
            label = "formation_spot",
        )
    }
    val links = ALL_LINKS.map { link ->
        link to animateFloatAsState(if (link in formation.links) 1f else 0f, LensMotion.pressScaleSpec(reduceMotion), label = "formation_link")
    }
    val pulse = rememberLoop(!reduceMotion, durationMillis = 2_200)
    val letters = formation.roles.map { role -> role?.let { stringResource(it.label).take(1).uppercase() } ?: "✓" }
    val measurer = rememberTextMeasurer()
    val style = LensTheme.type.action.copy(fontSize = fixedSp(LETTER_DP))
    // Só ilustra: a linha do modo já descreve a coordenação em texto.
    Canvas(modifier.fillMaxWidth().height(HEIGHT).clearAndSetSemantics {}) {
        val unit = minOf(size.width / 2 / FormationReach.x, size.height / 2 / FormationReach.y)
        fun at(index: Int) = center + spots[index].value * unit
        links.forEach { (link, alpha) ->
            if (alpha.value > 0f) {
                val from = at(link.first)
                val to = at(link.second)
                drawLine(colors.control, from, to, strokeWidth = 1.5.dp.toPx(), alpha = alpha.value)
                if (!reduceMotion) drawCircle(colors.accent, 3.dp.toPx(), from + (to - from) * pulse.value, alpha = alpha.value)
            }
        }
        val radius = NODE_RADIUS * unit
        drawCircle(LensBrand.Orange, radius, at(0))
        drawCircle(LensBrand.Ink, radius * 0.36f, at(0))
        letters.forEachIndexed { index, letter ->
            val spot = at(index + 1)
            drawCircle(colors.surface, radius, spot)
            drawCircle(colors.accent, radius, spot, style = Stroke(1.5.dp.toPx()))
            drawCentered(measurer, letter, style, colors.text, spot)
        }
    }
}

private val ALL_LINKS = Formation.entries.flatMap { it.links }.distinct()
private val HEIGHT = 184.dp
private const val LETTER_DP = 14f
internal const val NODE_RADIUS = 18f
