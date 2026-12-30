package io.github.playertwo1.promptlens.ui.swarm

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.swarm.ArtifactRef
import io.github.playertwo1.promptlens.swarm.ROUTINE_INVALID_OUTPUT
import io.github.playertwo1.promptlens.swarm.ROUTINE_REVIEW_REJECTED
import io.github.playertwo1.promptlens.swarm.SwarmArtifact
import io.github.playertwo1.promptlens.swarm.SwarmHub
import io.github.playertwo1.promptlens.swarm.SwarmMode
import io.github.playertwo1.promptlens.swarm.SwarmOutcome
import io.github.playertwo1.promptlens.swarm.SwarmReview
import io.github.playertwo1.promptlens.swarm.SwarmRole
import io.github.playertwo1.promptlens.swarm.SwarmRun
import io.github.playertwo1.promptlens.swarm.SwarmTaskSpec
import io.github.playertwo1.promptlens.swarm.SwarmTaskStatus
import io.github.playertwo1.promptlens.swarm.Verdict
import io.github.playertwo1.promptlens.swarm.VerdictParser
import io.github.playertwo1.promptlens.swarm.produces
import io.github.playertwo1.promptlens.ui.agent.ChevronIcon
import io.github.playertwo1.promptlens.ui.agent.clockTime
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensMarkdown
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.components.plainMarkdown
import io.github.playertwo1.promptlens.ui.components.previewLine
import io.github.playertwo1.promptlens.ui.editor.LensRowDivider
import io.github.playertwo1.promptlens.ui.theme.LensTheme

// Primeiro a lógica pura (o que mostrar a partir da execução), depois o corpo de cada modo.

/** Estado geral que a pessoa lê, combinando status, resultado e pausa. */
internal enum class RunState(@StringRes val label: Int, @StringRes val note: Int?) {
    Running(R.string.swarm_state_running, null),
    Paused(R.string.swarm_state_paused, R.string.swarm_note_paused),
    Complete(R.string.swarm_state_complete, R.string.swarm_note_complete),
    Partial(R.string.swarm_state_partial, R.string.swarm_note_partial),
    Refused(R.string.swarm_state_refused, R.string.swarm_note_refused),
    Interrupted(R.string.swarm_state_interrupted, R.string.swarm_note_interrupted),
    Cancelled(R.string.swarm_state_cancelled, R.string.swarm_note_cancelled),
    NeedsInput(R.string.swarm_state_needs_input, R.string.swarm_note_needs_input),
    Uncertain(R.string.swarm_state_uncertain, R.string.swarm_note_uncertain),
    Failed(R.string.swarm_state_failed, R.string.swarm_note_failed),
}

internal fun runState(run: SwarmRun): RunState = when {
    run.paused -> RunState.Paused
    run.status == SwarmTaskStatus.Running -> RunState.Running
    run.status == SwarmTaskStatus.Cancelled -> RunState.Cancelled
    run.outcome == SwarmOutcome.NeedsInput -> RunState.NeedsInput
    run.status == SwarmTaskStatus.Uncertain -> RunState.Uncertain
    run.outcome == SwarmOutcome.Complete -> RunState.Complete
    run.outcome == SwarmOutcome.Refused ||
        (run.finalSummary == null && run.tasks.values.any { it.lastFailure == "refused" }) -> RunState.Refused
    run.status == SwarmTaskStatus.Interrupted || run.outcome == SwarmOutcome.Interrupted -> RunState.Interrupted
    run.status == SwarmTaskStatus.Failed && run.finalSummary == null -> RunState.Failed
    else -> RunState.Partial
}

internal fun isOngoing(run: SwarmRun): Boolean = runState(run) == RunState.Running || runState(run) == RunState.Paused

internal fun canResume(run: SwarmRun): Boolean = run.status == SwarmTaskStatus.Interrupted || run.status == SwarmTaskStatus.Cancelled

/**
 * Chamadas em andamento quando a pessoa parou a execução. O resultado delas é desconhecido e retomar as
 * repete, então a tela avisa antes.
 */
internal fun stoppedInFlight(run: SwarmRun): Int = if (!canResume(run)) {
    0
} else {
    run.tasks.values.count { it.status == SwarmTaskStatus.Interrupted || it.status == SwarmTaskStatus.Cancelled }
}

/** A cota acabou antes desta tarefa, que já podia começar. Sem este aviso ela ficaria parada sem saída. */
internal fun stoppedByLimit(run: SwarmRun, taskId: String): Boolean = run.status != SwarmTaskStatus.Running &&
    !canResume(run) &&
    run.outcome == SwarmOutcome.Partial &&
    run.callsSpent >= run.plan.budget.maxCalls &&
    taskStatus(run, taskId) == SwarmTaskStatus.Pending &&
    run.spec(taskId)?.dependsOn.orEmpty().all { taskStatus(run, it) == SwarmTaskStatus.Completed }

/** Repetir vale só para o ramo que falhou, ficou incerto ou parou no limite, com o enxame parado. */
internal fun canRetry(run: SwarmRun, taskId: String): Boolean {
    if (run.status == SwarmTaskStatus.Running) return false
    val status = run.tasks[taskId]?.status
    return status == SwarmTaskStatus.Failed || status == SwarmTaskStatus.Uncertain || stoppedByLimit(run, taskId)
}

internal fun taskStatus(run: SwarmRun, taskId: String): SwarmTaskStatus = run.tasks[taskId]?.status ?: SwarmTaskStatus.Pending

@get:StringRes
internal val SwarmTaskStatus.label: Int
    get() = when (this) {
        SwarmTaskStatus.Pending -> R.string.swarm_task_pending
        SwarmTaskStatus.Running -> R.string.swarm_task_running
        SwarmTaskStatus.Completed -> R.string.swarm_task_completed
        SwarmTaskStatus.Failed -> R.string.swarm_task_failed
        SwarmTaskStatus.Blocked -> R.string.swarm_task_blocked
        SwarmTaskStatus.Cancelled -> R.string.swarm_task_cancelled
        SwarmTaskStatus.Interrupted -> R.string.swarm_task_interrupted
        SwarmTaskStatus.Uncertain -> R.string.swarm_task_uncertain
    }

/** O ícone muda junto com o texto: o estado nunca depende só de cor. */
@get:DrawableRes
internal val SwarmTaskStatus.icon: Int
    get() = when (this) {
        SwarmTaskStatus.Pending -> R.drawable.ic_minus
        SwarmTaskStatus.Running -> R.drawable.ic_clock
        SwarmTaskStatus.Completed -> R.drawable.ic_check
        SwarmTaskStatus.Failed, SwarmTaskStatus.Cancelled -> R.drawable.ic_close
        SwarmTaskStatus.Blocked -> R.drawable.ic_lock
        SwarmTaskStatus.Interrupted -> R.drawable.ic_minus
        SwarmTaskStatus.Uncertain -> R.drawable.ic_search
    }

@get:StringRes
internal val Verdict.label: Int
    get() = when (this) {
        Verdict.Approve -> R.string.swarm_verdict_approve
        Verdict.Reject -> R.string.swarm_verdict_reject
        Verdict.Tie -> R.string.swarm_verdict_tie
        Verdict.NeedsInput -> R.string.swarm_verdict_needs_input
        Verdict.Invalid -> R.string.swarm_verdict_invalid
    }

/** Motivo em linguagem simples para os códigos gravados pelo motor. */
@StringRes
internal fun failureText(code: String?): Int = when (code) {
    "reauth" -> R.string.swarm_fail_reauth
    "forbidden" -> R.string.swarm_fail_forbidden
    "usage_limit" -> R.string.swarm_fail_usage_limit
    "offline" -> R.string.swarm_fail_offline
    "outcome_unknown" -> R.string.swarm_fail_uncertain
    "service_unavailable" -> R.string.swarm_fail_service
    "storage_unavailable" -> R.string.swarm_fail_storage
    "browser_unavailable" -> R.string.swarm_fail_browser
    "login_timed_out" -> R.string.swarm_fail_login_timeout
    "model_unavailable" -> R.string.swarm_fail_model
    "refused" -> R.string.swarm_fail_refused
    "output_limit" -> R.string.swarm_fail_output_limit
    "request_too_large" -> R.string.swarm_fail_too_large
    "approval_required" -> R.string.swarm_fail_approval
    "mask_failed" -> R.string.swarm_fail_mask
    ROUTINE_INVALID_OUTPUT -> R.string.swarm_routine_fail_output
    ROUTINE_REVIEW_REJECTED -> R.string.swarm_routine_fail_review_rejected
    SwarmHub.BLOCK_ACCOUNT -> R.string.swarm_fail_account
    SwarmHub.BLOCK_SOURCE -> R.string.swarm_fail_source
    SwarmHub.BLOCK_UNCONFIRMED -> R.string.swarm_fail_source_unconfirmed
    else -> R.string.swarm_fail_unexpected
}

internal fun SwarmRun.spec(taskId: String): SwarmTaskSpec? = plan.tasks.firstOrNull { it.id == taskId }

internal fun SwarmTaskSpec.model(): String = modelName.ifEmpty { modelId }

/** Segundos da última tentativa concluída, ou nulo. */
internal fun taskSeconds(run: SwarmRun, taskId: String): Long? {
    val attempt = run.tasks[taskId]?.attempts?.lastOrNull { it.status == SwarmTaskStatus.Completed } ?: return null
    return attempt.finishedAt?.let { (it - attempt.startedAt) / 1000 }
}

internal fun latestArtifact(run: SwarmRun, taskId: String): SwarmArtifact? = run.tasks[taskId]?.latestArtifactId?.let(run::latestValidArtifact)

internal fun SwarmArtifact.ref() = ArtifactRef(id, version)

internal fun findArtifact(run: SwarmRun, ref: ArtifactRef): SwarmArtifact? = run.artifacts.lastOrNull { it.id == ref.artifactId && it.version == ref.version }

internal fun isStale(run: SwarmRun, artifact: SwarmArtifact): Boolean = artifact.invalidated || run.artifacts.any { it.id == artifact.id && it.version > artifact.version }

/** Pareceres chegam em JSON; a tela mostra o resumo, nunca o JSON. */
internal val SwarmRole.answersWithVerdict: Boolean
    get() = this == SwarmRole.Verifier || this == SwarmRole.Challenger || this == SwarmRole.Reviewer || this == SwarmRole.Arbiter

internal fun arbiterReview(run: SwarmRun): SwarmReview? = run.reviews.lastOrNull { it.reviewerRole == SwarmRole.Arbiter && !it.invalidated }

internal fun arbiterText(review: SwarmReview): String = VerdictParser.parse(review.rawText).summary ?: review.rawText

/** Tarefas cujo texto entrou no resultado final. */
internal fun finalAuthors(run: SwarmRun): List<SwarmTaskSpec> {
    val summary = run.finalSummary ?: return emptyList()
    val ids = if (run.plan.mode == SwarmMode.Debate) {
        listOfNotNull(arbiterReview(run)?.taskId)
    } else {
        run.artifacts.filter { !it.invalidated && it.content.isNotBlank() && it.content in summary }.map { it.taskId }.distinct()
    }
    return ids.mapNotNull { run.spec(it) }
}

/** Tarefas do contador no Paralelo: só as entregas, ou todas as etapas quando é uma rotina. */
internal fun countedTasks(run: SwarmRun): List<SwarmTaskSpec> = if (run.plan.routine != null) run.plan.tasks else run.plan.tasks.filter { it.role.produces }

internal fun milestones(run: SwarmRun): List<SwarmTaskSpec> = run.plan.tasks.filter { it.role == SwarmRole.Executor || it.role == SwarmRole.Worker }

internal fun reviewerFor(run: SwarmRun, executorId: String): SwarmTaskSpec? {
    val reviewers = run.plan.tasks.filter { it.role == SwarmRole.Reviewer || it.role == SwarmRole.Verifier }
    return reviewers.firstOrNull { executorId in it.dependsOn } ?: reviewers.firstOrNull()
}

internal fun isAccepted(run: SwarmRun, executorId: String): Boolean {
    val artifact = latestArtifact(run, executorId) ?: return false
    return run.reviews.any {
        !it.invalidated &&
            it.verdict == Verdict.Approve &&
            it.targetArtifactId == artifact.id &&
            it.targetArtifactVersion == artifact.version
    }
}

/** Primeiro marco ainda não aceito; com todos aceitos, o último. */
internal fun currentMilestone(run: SwarmRun): Int {
    val list = milestones(run)
    val open = list.indexOfFirst { !isAccepted(run, it.id) }
    return if (open >= 0) open else list.lastIndex.coerceAtLeast(0)
}

internal enum class StageKind(@StringRes val label: Int) {
    Proposal(R.string.swarm_stage_proposal),
    Counter(R.string.swarm_stage_counter),
    Fix(R.string.swarm_stage_fix),
    Recheck(R.string.swarm_stage_recheck),
}

internal enum class StageState { Pending, Active, Done, Skipped }

internal data class BoostStage(
    val kind: StageKind,
    val state: StageState,
    val artifact: SwarmArtifact? = null,
    val review: SwarmReview? = null,
)

/** As quatro etapas do Boost. Pareceres de versões antigas continuam contando como histórico. */
internal fun boostStages(run: SwarmRun): List<BoostStage> {
    fun round(artifact: SwarmArtifact) = artifact.step.substringAfter(':', "").toIntOrNull() ?: 0
    val candidates = run.artifacts.filter { it.step.startsWith("candidate:") }
    val proposal = candidates.firstOrNull { round(it) == 1 }
    val fix = candidates.lastOrNull { round(it) >= 2 }
    val reviewed = run.reviews.mapNotNull { review ->
        run.artifacts.firstOrNull { "${it.id}@${it.version}" == review.id }?.let { it to review }
    }
    val challenges = reviewed.filter { it.first.step.startsWith("challenge:") }
    val counter = challenges.lastOrNull { it.second.objections.isNotEmpty() } ?: challenges.firstOrNull()
    val recheck = reviewed.lastOrNull {
        it.first.step.startsWith("verify:") || (it.first.step.startsWith("challenge:") && round(it.first) >= 2)
    }

    val running = run.plan.tasks.firstOrNull { taskStatus(run, it.id) == SwarmTaskStatus.Running }
    val later = run.iterationsUsed >= 2
    val active = when (running?.role) {
        null -> null
        SwarmRole.Verifier -> StageKind.Recheck
        SwarmRole.Challenger, SwarmRole.Critic, SwarmRole.Reviewer -> if (later) StageKind.Recheck else StageKind.Counter
        else -> if (later) StageKind.Fix else StageKind.Proposal
    }
    val done = run.outcome == SwarmOutcome.Complete
    fun stage(kind: StageKind, artifact: SwarmArtifact?, review: SwarmReview? = null) = BoostStage(
        kind = kind,
        state = when {
            active == kind -> StageState.Active
            artifact != null -> StageState.Done
            done -> StageState.Skipped
            else -> StageState.Pending
        },
        artifact = artifact,
        review = review,
    )
    return listOf(
        stage(StageKind.Proposal, proposal),
        stage(StageKind.Counter, counter?.first, counter?.second),
        stage(StageKind.Fix, fix),
        stage(StageKind.Recheck, recheck?.first, recheck?.second),
    )
}

internal fun boostFraction(run: SwarmRun, stages: List<BoostStage>): Float = if (run.outcome == SwarmOutcome.Complete) 1f else stages.count { it.state == StageState.Done } / stages.size.toFloat()

/** Versões entregues de [artifactId], da primeira para a última. */
internal fun artifactVersions(run: SwarmRun, artifactId: String): List<SwarmArtifact> = run.artifacts.filter { it.id == artifactId }.distinctBy { it.version }.sortedBy { it.version }

/** Versão logo antes de [artifact], ou nula na primeira. */
internal fun previousVersion(run: SwarmRun, artifact: SwarmArtifact): SwarmArtifact? = artifactVersions(run, artifact.id).lastOrNull { it.version < artifact.version }

/** Resultado revisado: só o Teamwork que terminou com todos os marcos aprovados. */
internal fun isRevised(run: SwarmRun): Boolean = run.plan.mode == SwarmMode.Teamwork && runState(run) == RunState.Complete

internal fun approvedMilestones(run: SwarmRun): Int = milestones(run).count { isAccepted(run, it.id) }

/** Maior versão entregue entre os marcos. */
internal fun deliveredVersion(run: SwarmRun): Int = milestones(run).maxOfOrNull { latestArtifact(run, it.id)?.version ?: 0 } ?: 0

/**
 * Pedidos do revisor sobre versões anteriores à aceita. A versão nova invalida o parecer antigo, então a
 * lista vem dos pareceres; o que declarou outra versão que não a recebida fica fora.
 */
internal fun fixedObjections(run: SwarmRun): List<String> = run.reviews.filter { review ->
    val accepted = latestArtifact(run, review.targetArtifactId)?.takeIf { isAccepted(run, it.id) }
    val target = ArtifactRef(review.targetArtifactId, review.targetArtifactVersion)
    accepted != null &&
        target.version < accepted.version &&
        review.verdict != Verdict.Approve &&
        run.artifacts.any { "${it.id}@${it.version}" == review.id && target in it.inputRefs }
}.flatMap { it.objections }.distinct()

/** Parecer do verificador do Paralelo que não aprovou o resultado, se houver. */
internal fun refusingReview(run: SwarmRun, taskId: String): SwarmReview? = run.reviews.lastOrNull { it.taskId == taskId && it.reviewerRole == SwarmRole.Verifier }
    ?.takeIf { if (it.invalidated) run.discardedReview(taskId) != null else it.verdict != Verdict.Approve }

private val SwarmReview.outcomeLabel: Int
    @StringRes get() = if (invalidated) R.string.swarm_review_discarded else verdict.label

internal fun lastReview(run: SwarmRun): SwarmReview? = run.reviews.lastOrNull {
    !it.invalidated && (it.reviewerRole == SwarmRole.Reviewer || it.reviewerRole == SwarmRole.Verifier)
}

private const val PROMPT_TITLE_CHARS = 60

/** Objetivo em uma linha, para o título do prompt salvo. */
internal fun promptTitle(goal: String): String {
    val line = goal.replace(Regex("\\s+"), " ").trim().take(PROMPT_TITLE_CHARS)
    // Não corta um emoji ao meio.
    return (if (line.lastOrNull()?.isHighSurrogate() == true) line.dropLast(1) else line).trimEnd()
}

private val RingSize = 88.dp
private const val PREVIEW_LINES = 8

/** Avanço da execução. Enquanto ela corre (ou está pausada), os agentes aparecem em órbita. */
@Composable
private fun Progress(run: SwarmRun, fraction: Float, title: String, subtitle: String) {
    val colors = LensTheme.colors
    if (isOngoing(run)) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.fillMaxWidth()) {
            SwarmOrbit(run, fraction)
            Spacer(Modifier.height(Gap))
            Text(text = title, style = LensTheme.type.appName, color = colors.text)
            LensCaption(subtitle)
            SwarmStepBars(run, Modifier.padding(top = Gap))
        }
        return
    }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        SwarmProgressIris(fraction, RingSize)
        Column(Modifier.weight(1f)) {
            Text(text = title, style = LensTheme.type.appName, color = colors.text)
            LensCaption(subtitle)
        }
    }
}

@Composable
private fun workingAgents(run: SwarmRun): String {
    val working = run.tasks.values.count { it.status == SwarmTaskStatus.Running }
    return if (working > 0) {
        pluralStringResource(R.plurals.swarm_agents_working, working, working)
    } else {
        stringResource(R.string.swarm_run_agents_idle)
    }
}

/** Linha com bloco de ícone e divisória; só é botão quando há o que abrir. */
@Composable
internal fun Item(headline: String, supporting: String, @DrawableRes icon: Int, onClick: (() -> Unit)? = null) {
    Column {
        LensListRow(
            headline = headline,
            supporting = supporting,
            leading = { LensTile(icon = icon) },
            trailing = if (onClick != null) {
                { ChevronIcon() }
            } else {
                null
            },
            onClick = onClick,
            horizontalPadding = 0.dp,
        )
        LensRowDivider()
    }
}

@Composable
internal fun TextCard(title: String, body: String?, onClick: (() -> Unit)? = null) {
    val colors = LensTheme.colors
    val click = if (onClick != null) Modifier.clip(LensTheme.shapes.panel).clickable(role = Role.Button, onClick = onClick) else Modifier
    LensCard(modifier = click) {
        Text(text = title, style = LensTheme.type.action, color = colors.text)
        if (!body.isNullOrBlank()) {
            Spacer(Modifier.height(8.dp))
            if (onClick != null) {
                Text(
                    text = remember(body) { plainMarkdown(body) },
                    style = LensTheme.type.body,
                    color = colors.text,
                    maxLines = PREVIEW_LINES,
                    overflow = TextOverflow.Ellipsis,
                )
            } else {
                LensMarkdown(body)
            }
        }
    }
}

@Composable
internal fun Field(label: Int, value: String) {
    LensCaption(stringResource(label))
    Text(text = value, style = LensTheme.type.action, color = LensTheme.colors.text)
    Spacer(Modifier.height(8.dp))
}

@Composable
internal fun roleName(role: SwarmRole, name: String): String = stringResource(R.string.swarm_run_role_name, stringResource(role.label), name)

@Composable
private fun TaskRow(run: SwarmRun, spec: SwarmTaskSpec, onOpen: (ArtifactRef) -> Unit) {
    val status = taskStatus(run, spec.id)
    val seconds = taskSeconds(run, spec.id)
    // O verificador pode terminar bem e reprovar o resultado: a linha mostra o parecer, não só "concluído".
    val refused = refusingReview(run, spec.id)
    val text = if (refused != null) {
        stringResource(refused.outcomeLabel)
    } else if (status == SwarmTaskStatus.Completed && seconds != null) {
        stringResource(R.string.swarm_task_completed_in, seconds.toInt())
    } else {
        stringResource(status.label)
    }
    val artifact = latestArtifact(run, spec.id)
    Item(
        headline = spec.title,
        supporting = "${stringResource(spec.role.label)} · ${spec.model()} · $text",
        icon = if (refused != null) R.drawable.ic_close else status.icon,
        onClick = artifact?.let { { onOpen(it.ref()) } },
    )
}

@Composable
internal fun ParallelBody(run: SwarmRun, onOpen: (ArtifactRef) -> Unit) {
    val deliveries = countedTasks(run)
    val done = deliveries.count { taskStatus(run, it.id) == SwarmTaskStatus.Completed }
    Progress(
        run = run,
        fraction = if (deliveries.isEmpty()) 0f else done / deliveries.size.toFloat(),
        title = pluralStringResource(R.plurals.swarm_tasks_done, deliveries.size, done, deliveries.size),
        subtitle = workingAgents(run),
    )
    Column {
        // Integrador e verificador entram na lista quando começam.
        run.plan.tasks.filter { it in deliveries || taskStatus(run, it.id) != SwarmTaskStatus.Pending }
            .forEach { TaskRow(run, it, onOpen) }
    }
    val remaining = deliveries.size - done
    if (remaining > 0 && run.status == SwarmTaskStatus.Running && run.plan.tasks.any { it.role == SwarmRole.Integrator }) {
        LensNote(text = pluralStringResource(R.plurals.swarm_integration_waits, remaining, remaining))
    }
    run.plan.tasks.mapNotNull { refusingReview(run, it.id) }.forEach { review ->
        LensCard {
            Text(text = stringResource(review.outcomeLabel), style = LensTheme.type.action, color = LensTheme.colors.text)
            VerdictReasons(review.objections, review.question, review.rawText.takeIf { review.verdict == Verdict.Invalid })
        }
    }
}

/** O porquê de um parecer: cada objeção, a pergunta à pessoa e, se não deu para ler, o texto recebido. */
@Composable
internal fun VerdictReasons(objections: List<String>, question: String?, unreadable: String?) {
    (objections + listOfNotNull(question, unreadable)).filter { it.isNotBlank() }.forEach {
        Spacer(Modifier.height(8.dp))
        Text(text = it, style = LensTheme.type.body, color = LensTheme.colors.text)
    }
}

@Composable
internal fun BoostBody(run: SwarmRun, onOpen: (ArtifactRef) -> Unit) {
    val stages = boostStages(run)
    val active = stages.firstOrNull { it.state == StageState.Active }
    Progress(
        run = run,
        fraction = boostFraction(run, stages),
        title = stringResource(R.string.swarm_run_round, run.iterationsUsed.coerceAtLeast(1), run.plan.budget.maxIterations),
        subtitle = if (active != null) {
            stringResource(R.string.swarm_run_stage_active, stringResource(active.kind.label))
        } else {
            stringResource(runState(run).label)
        },
    )
    Column {
        stages.forEach { stage ->
            val supporting = when {
                stage.state == StageState.Active -> stringResource(R.string.swarm_task_running)
                stage.state == StageState.Skipped -> stringResource(R.string.swarm_stage_skipped)
                stage.state == StageState.Pending -> stringResource(R.string.swarm_stage_waiting)
                stage.review != null && run.discardedReview(stage.review.taskId) == stage.review ->
                    stringResource(R.string.swarm_review_discarded)
                stage.review != null -> stage.review.objections.firstOrNull()
                    ?: stringResource(R.string.swarm_stage_none_found)
                else -> stage.artifact?.content?.let { previewLine(it) }.orEmpty()
            }
            Item(
                headline = stringResource(stage.kind.label),
                supporting = supporting,
                icon = when {
                    stage.state == StageState.Active -> R.drawable.ic_clock
                    stage.state != StageState.Done -> R.drawable.ic_minus
                    stage.kind == StageKind.Counter -> R.drawable.ic_search
                    else -> R.drawable.ic_check
                },
                onClick = stage.artifact?.let { { onOpen(it.ref()) } },
            )
        }
    }
    TextCard(
        title = stringResource(R.string.swarm_run_exit),
        body = run.plan.criteria.joinToString("\n").ifEmpty { stringResource(R.string.swarm_run_exit_default) },
    )
    val fix = stages.first { it.kind == StageKind.Fix }.artifact
    (fix ?: stages.first().artifact)?.let { artifact ->
        LensSecondaryButton(
            text = stringResource(if (fix != null) R.string.swarm_run_view_fix else R.string.swarm_run_view_proposal),
            onClick = { onOpen(artifact.ref()) },
            icon = R.drawable.ic_eye,
        )
    }
}

@Composable
internal fun TeamworkBody(run: SwarmRun, onOpen: (ArtifactRef) -> Unit) {
    val list = milestones(run)
    if (list.isEmpty()) return
    val index = currentMilestone(run)
    if (isOngoing(run)) {
        val approved = approvedMilestones(run)
        Progress(
            run = run,
            fraction = approved / list.size.toFloat(),
            title = pluralStringResource(R.plurals.swarm_milestones_approved, approved, approved),
            subtitle = workingAgents(run),
        )
    }
    Column {
        list.take(index).forEach { TaskRow(run, it, onOpen) }
        val executor = list[index]
        val artifact = latestArtifact(run, executor.id)
        val status = taskStatus(run, executor.id)
        val accepted = isAccepted(run, executor.id)
        Item(
            headline = roleName(executor.role, executor.model()),
            supporting = when {
                artifact == null || status != SwarmTaskStatus.Completed ->
                    "${executor.title} · ${stringResource(status.label)}"
                accepted -> stringResource(R.string.swarm_run_accepted, artifact.version)
                else -> "${executor.title} · ${stringResource(R.string.swarm_run_delivered, artifact.version)}"
            },
            icon = status.icon,
            onClick = artifact?.let { { onOpen(it.ref()) } },
        )
        reviewerFor(run, executor.id)?.let { reviewer ->
            val points = run.openObjections().count { it.targetArtifactId == executor.id }
            val response = latestArtifact(run, reviewer.id)
            Item(
                headline = roleName(reviewer.role, reviewer.model()),
                supporting = when {
                    taskStatus(run, reviewer.id) == SwarmTaskStatus.Running -> stringResource(R.string.swarm_run_review_running)
                    accepted -> stringResource(R.string.swarm_verdict_approve)
                    run.discardedReview(reviewer.id) != null -> stringResource(R.string.swarm_review_discarded)
                    points > 0 -> pluralStringResource(R.plurals.swarm_points_blocking, points, points)
                    else -> stringResource(R.string.swarm_run_review_waiting)
                },
                icon = R.drawable.ic_eye,
                onClick = response?.let { { onOpen(it.ref()) } },
            )
        }
    }
    val executorId = list[index].id
    val open = run.openObjections().filter { it.targetArtifactId == executorId }
    if (open.isNotEmpty()) {
        val last = open.last()
        LensCard {
            Text(
                text = pluralStringResource(R.plurals.swarm_points_blocking, open.size, open.size),
                style = LensTheme.type.action,
                color = LensTheme.colors.text,
            )
            open.forEach {
                Spacer(Modifier.height(8.dp))
                Text(text = it.message, style = LensTheme.type.body, color = LensTheme.colors.text)
            }
            Spacer(Modifier.height(Gap))
            LensSecondaryButton(
                text = stringResource(R.string.swarm_run_open_version, last.targetArtifactVersion),
                onClick = { onOpen(ArtifactRef(last.targetArtifactId, last.targetArtifactVersion)) },
                icon = R.drawable.ic_file,
                fillMaxWidth = false,
            )
        }
    }
    if (index < list.lastIndex && !isAccepted(run, executorId)) LensNote(text = stringResource(R.string.swarm_run_next_waits))
    LensCaption(stringResource(R.string.swarm_run_not_publish))
}

/** Resultado revisado (A19): anel, o que mudou, parecer e fontes. Os botões vêm logo abaixo. */
@Composable
internal fun RevisedBody(run: SwarmRun, onOpen: (ArtifactRef) -> Unit) {
    val colors = LensTheme.colors
    val approved = approvedMilestones(run)
    val version = deliveredVersion(run)
    Progress(
        run = run,
        fraction = 1f,
        title = pluralStringResource(R.plurals.swarm_milestones_approved, approved, approved),
        subtitle = stringResource(R.string.swarm_run_version_reviewed, version),
    )
    val changes = fixedObjections(run)
    LensCard {
        Text(text = stringResource(R.string.swarm_run_changes), style = LensTheme.type.action, color = colors.text)
        Spacer(Modifier.height(8.dp))
        if (changes.isEmpty()) {
            // Com mais de uma versão houve correção, mesmo que o revisor não tenha dito qual.
            val none = if (version <= 1) R.string.swarm_run_first_approved else R.string.swarm_run_final_approved
            Text(text = stringResource(none), style = LensTheme.type.body, color = colors.text)
        } else {
            LensCaption(stringResource(R.string.swarm_run_fixed_points))
            changes.forEach { Text(text = "• $it", style = LensTheme.type.body, color = colors.text) }
        }
    }
    Column {
        lastReview(run)?.let { review ->
            val response = run.artifacts.firstOrNull { "${it.id}@${it.version}" == review.id }
            Item(
                headline = stringResource(R.string.swarm_run_open_review),
                supporting = stringResource(
                    R.string.swarm_run_review_line,
                    run.spec(review.taskId)?.model() ?: review.modelId,
                    review.targetArtifactVersion,
                    clockTime(review.createdAt),
                ),
                icon = R.drawable.ic_eye,
                onClick = response?.let { { onOpen(it.ref()) } },
            )
        }
        val names = run.plan.context.map { it.name }
        if (names.isNotEmpty()) {
            var expanded by rememberSaveable(run.id) { mutableStateOf(false) }
            val state = stringResource(if (expanded) R.string.swarm_run_expanded else R.string.swarm_run_collapsed)
            LensListRow(
                headline = stringResource(R.string.swarm_run_check_sources),
                supporting = pluralStringResource(
                    R.plurals.swarm_source_files,
                    names.size,
                    names.joinToString(", "),
                    names.size,
                ),
                leading = { LensTile(icon = R.drawable.ic_file) },
                trailing = { ChevronIcon() },
                onClick = { expanded = !expanded },
                horizontalPadding = 0.dp,
                modifier = Modifier.testTag("swarm_sources").semantics { stateDescription = state },
            )
            if (expanded) {
                names.forEach {
                    Text(text = it, style = LensTheme.type.body, color = colors.text, modifier = Modifier.padding(vertical = 4.dp))
                }
            }
        }
    }
}

@Composable
internal fun DebateBody(run: SwarmRun, isPrivate: Boolean, actions: SwarmRunActions, onOpen: (ArtifactRef) -> Unit) {
    val debaters = run.plan.tasks.filter { it.role.produces }
    if (isOngoing(run)) {
        val total = run.plan.tasks.size
        val done = run.plan.tasks.count { taskStatus(run, it.id) == SwarmTaskStatus.Completed }
        Progress(
            run = run,
            fraction = if (total == 0) 0f else done / total.toFloat(),
            title = pluralStringResource(R.plurals.swarm_tasks_done, total, done, total),
            subtitle = workingAgents(run),
        )
    }
    LensSectionTitle(stringResource(R.string.swarm_run_proposals))
    debaters.forEach { spec ->
        // A crítica do mesmo autor usa outro id, então aqui fica sempre a proposta.
        val proposal = run.latestValidArtifact(spec.id)
        TextCard(
            title = "${spec.title} · ${spec.model()}",
            body = proposal?.content ?: stringResource(taskStatus(run, spec.id).label),
            onClick = proposal?.let { { onOpen(it.ref()) } },
        )
    }
    val critiques = run.artifacts.filter { it.step.startsWith("critique:") && !it.invalidated }
    if (critiques.isNotEmpty()) {
        LensSectionTitle(stringResource(R.string.swarm_run_critiques))
        Column {
            critiques.forEach { critique ->
                val spec = run.spec(critique.taskId)
                Item(
                    headline = spec?.title ?: stringResource(critique.authorRole.label),
                    supporting = spec?.model() ?: critique.modelId,
                    icon = R.drawable.ic_search,
                    onClick = { onOpen(critique.ref()) },
                )
            }
        }
    }
    val review = arbiterReview(run)
    val arbiter = run.plan.tasks.firstOrNull { it.role == SwarmRole.Arbiter }
    LensSectionTitle(stringResource(R.string.swarm_run_arbiter))
    if (review != null) {
        val response = run.artifacts.firstOrNull { "${it.id}@${it.version}" == review.id }
        TextCard(
            title = stringResource(review.verdict.label),
            body = arbiterText(review),
            onClick = response?.let { { onOpen(it.ref()) } },
        )
    } else {
        LensCaption(stringResource(arbiter?.let { taskStatus(run, it.id) }?.label ?: R.string.swarm_task_pending))
    }
    if (run.minorityArguments.isNotEmpty()) {
        TextCard(
            title = stringResource(R.string.swarm_run_minority),
            body = run.minorityArguments.joinToString("\n") { "• $it" },
        )
    }
    if (runState(run) == RunState.NeedsInput) {
        // O estado salvo pelo sistema vai ao disco: resposta de execução privada fica só na memória.
        val answerState = if (isPrivate) remember(run.id) { mutableStateOf("") } else rememberSaveable(run.id) { mutableStateOf("") }
        var answer by answerState
        Text(
            text = run.pendingQuestion?.ifBlank { null } ?: stringResource(R.string.swarm_run_question_default),
            style = LensTheme.type.action,
            color = LensTheme.colors.text,
        )
        OutlinedTextField(
            value = answer,
            onValueChange = { answer = it },
            label = { Text(stringResource(R.string.swarm_run_answer_label)) },
            textStyle = LensTheme.type.body.copy(color = LensTheme.colors.text),
            shape = LensTheme.shapes.control,
            minLines = 2,
            modifier = Modifier.fillMaxWidth(),
        )
        LensPrimaryButton(
            text = stringResource(R.string.swarm_run_answer_send),
            onClick = {
                actions.onAnswer(answer)
                answer = ""
            },
            enabled = answer.isNotBlank() && !actions.otherProject,
            icon = R.drawable.ic_send,
            modifier = Modifier.testTag("swarm_answer"),
        )
    }
}
