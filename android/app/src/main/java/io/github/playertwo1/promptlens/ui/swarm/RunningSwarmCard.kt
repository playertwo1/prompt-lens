package io.github.playertwo1.promptlens.ui.swarm

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.swarm.SwarmRun
import io.github.playertwo1.promptlens.swarm.SwarmTaskStatus
import io.github.playertwo1.promptlens.ui.components.irisBlades
import io.github.playertwo1.promptlens.ui.components.rememberSystemReduceMotion
import io.github.playertwo1.promptlens.ui.theme.LensBrand
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/** Execução em andamento ou pausada mexida por último. É a que vale destacar em Agentes. */
internal fun ongoingRun(runs: Collection<SwarmRun>): SwarmRun? = runs
    .filter(::isOngoing)
    .maxByOrNull { it.updatedAt }

/** Atalho em laranja para o enxame em andamento, com a íris em linhas girando enquanto ele trabalha. */
@Composable
internal fun RunningSwarmCard(run: SwarmRun, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val state = runState(run)
    val tasks = countedTasks(run)
    val total = tasks.size
    val done = tasks.count { taskStatus(run, it.id) == SwarmTaskStatus.Completed }
    val ink = LensBrand.Ink
    val turn = rememberLoop(moving = state == RunState.Running && !rememberSystemReduceMotion(), durationMillis = 9_000)
    Row(
        modifier = modifier
            .testTag("swarm_running_card")
            .fillMaxWidth()
            .clip(RoundedCornerShape(28.dp))
            .background(LensBrand.Orange)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(18.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Canvas(Modifier.size(56.dp)) {
            val stroke = 2.dp.toPx()
            val radius = size.minDimension / 2 - stroke
            drawCircle(ink, radius, style = Stroke(stroke))
            irisBlades(radius, radius * 0.42f, turn.value * 360f).forEach {
                drawLine(ink, center + it.inner, center + it.outer, stroke, StrokeCap.Round)
            }
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                text = "${stringResource(run.plan.label)} · ${stringResource(state.label)}",
                style = LensTheme.type.caption,
                color = ink,
            )
            Text(text = run.plan.goal, style = LensTheme.type.appName, color = ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
            Box(Modifier.fillMaxWidth().height(4.dp).background(ink.copy(alpha = 0.22f), CircleShape)) {
                if (total > 0) Box(Modifier.fillMaxWidth(done / total.toFloat()).height(4.dp).background(ink, CircleShape))
            }
            Text(text = pluralStringResource(R.plurals.swarm_tasks_done, total, done, total), style = LensTheme.type.caption, color = ink)
        }
    }
}
