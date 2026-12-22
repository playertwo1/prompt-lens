package io.github.playertwo1.promptlens.ui.swarm

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.swarm.ArtifactRef
import io.github.playertwo1.promptlens.swarm.SwarmMode
import io.github.playertwo1.promptlens.swarm.SwarmRun
import io.github.playertwo1.promptlens.swarm.SwarmTaskStatus
import io.github.playertwo1.promptlens.swarm.VerdictParser
import io.github.playertwo1.promptlens.swarm.canAddRound
import io.github.playertwo1.promptlens.ui.agent.ChevronIcon
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensChip
import io.github.playertwo1.promptlens.ui.components.LensIconButton
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.components.LocalOpenHistory
import io.github.playertwo1.promptlens.ui.editor.LensScreenTitle
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/** Ações da pessoa sobre uma execução. */
class SwarmRunActions(
    val onPause: () -> Unit,
    val onResume: () -> Unit,
    val onCancel: () -> Unit,
    val onRetry: (taskId: String) -> Unit,
    val onAnswer: (String) -> Unit,
    val onAddRound: () -> Unit,
    val onDelete: () -> Unit,
)

internal val Gap = 12.dp

/** Linha de uma execução para listas: modo, objetivo e estado. */
@Composable
fun SwarmRunRow(run: SwarmRun, onClick: () -> Unit, modifier: Modifier = Modifier) {
    LensListRow(
        headline = run.plan.goal,
        supporting = "${stringResource(run.plan.mode.label)} · ${stringResource(runState(run).label)}",
        leading = { LensTile(icon = run.plan.mode.icon) },
        trailing = { ChevronIcon() },
        onClick = onClick,
        modifier = modifier,
    )
}

@Composable
fun SwarmRunContent(
    run: SwarmRun,
    isPrivate: Boolean,
    actions: SwarmRunActions,
    onOpenArtifact: (ArtifactRef) -> Unit,
    onInsert: (String) -> Unit,
    onContinue: ((String) -> Unit)?,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val state = runState(run)
    Screen(onBack, modifier.testTag("swarm_run")) {
        Chips(run)
        LensScreenTitle(text = run.plan.goal)
        if (isPrivate) LensCaption(stringResource(R.string.swarm_run_private))
        state.note?.let {
            LensNote(
                text = stringResource(it),
                borderColor = when (state) {
                    RunState.Complete -> LensTheme.colors.success
                    RunState.Failed, RunState.Refused -> LensTheme.colors.error
                    else -> LensTheme.colors.approval
                },
            )
        }
        when (run.plan.mode) {
            SwarmMode.Parallel -> ParallelBody(run, onOpenArtifact)
            SwarmMode.Boost -> BoostBody(run, onOpenArtifact)
            SwarmMode.Teamwork -> TeamworkBody(run, onOpenArtifact)
            SwarmMode.Debate -> DebateBody(run, actions, onOpenArtifact)
        }
        Problems(run, actions.onRetry)
        FinalResult(run, onInsert, onContinue)
        if (canAddRound(run)) {
            val teamwork = run.plan.mode == SwarmMode.Teamwork
            LensPrimaryButton(
                text = stringResource(if (teamwork) R.string.swarm_run_return_executor else R.string.swarm_run_add_round),
                onClick = actions.onAddRound,
                icon = if (teamwork) R.drawable.ic_back else R.drawable.ic_bolt,
            )
        }
        Controls(run, actions)
    }
}

/** Detalhe de uma versão: quem escreveu, de onde veio e o que foi dito sobre ela. */
@Composable
fun SwarmArtifactContent(
    run: SwarmRun,
    ref: ArtifactRef,
    onOpenArtifact: (ArtifactRef) -> Unit,
    onInsert: (String) -> Unit,
    onContinue: ((String) -> Unit)?,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LensTheme.colors
    val artifact = findArtifact(run, ref)
    key(ref) {
        Screen(onBack, modifier) {
            if (artifact == null) {
                LensNote(text = stringResource(R.string.swarm_art_missing))
                return@Screen
            }
            val spec = run.spec(artifact.taskId)
            LensScreenTitle(text = spec?.title ?: stringResource(artifact.authorRole.label))
            if (isStale(run, artifact)) LensNote(text = stringResource(R.string.swarm_art_old), borderColor = colors.approval)
            LensCard {
                Field(R.string.swarm_art_author, stringResource(artifact.authorRole.label))
                Field(R.string.swarm_art_model, spec?.model() ?: artifact.modelId)
                Field(R.string.swarm_art_account, spec?.accountName?.ifEmpty { null } ?: artifact.account.accountId)
                LensCaption(stringResource(R.string.swarm_art_version, artifact.version))
            }
            val verdict = if (artifact.authorRole.answersWithVerdict) VerdictParser.parse(artifact.content) else null
            val text = if (verdict == null) artifact.content else verdict.summary
            if (verdict != null) LensCaption(stringResource(verdict.verdict.label))
            if (!text.isNullOrBlank()) {
                SelectionContainer { Text(text = text, style = LensTheme.type.body, color = colors.text) }
            }
            if (artifact.inputRefs.isNotEmpty()) {
                LensSectionTitle(stringResource(R.string.swarm_art_inputs))
                artifact.inputRefs.forEach { input ->
                    val source = findArtifact(run, input)
                    val title = source?.let { run.spec(it.taskId)?.title } ?: input.artifactId
                    Item(
                        headline = title,
                        supporting = stringResource(R.string.swarm_art_version, input.version),
                        icon = R.drawable.ic_file,
                        onClick = source?.let { { onOpenArtifact(input) } },
                    )
                }
            }
            val reviews = run.reviews.filter { it.targetArtifactId == ref.artifactId && it.targetArtifactVersion == ref.version }
            if (reviews.isNotEmpty()) {
                LensSectionTitle(stringResource(R.string.swarm_art_reviews))
                reviews.forEach { review ->
                    val stale = if (review.invalidated) " · " + stringResource(R.string.swarm_art_stale) else ""
                    Item(
                        headline = roleName(review.reviewerRole, run.spec(review.taskId)?.model() ?: review.modelId),
                        supporting = stringResource(review.verdict.label) + stale,
                        icon = R.drawable.ic_eye,
                    )
                }
            }
            val objections = run.objections.filter { it.targetArtifactId == ref.artifactId && it.targetArtifactVersion == ref.version }
            if (objections.isNotEmpty()) {
                LensSectionTitle(stringResource(R.string.swarm_art_objections))
                objections.forEach { objection ->
                    LensCard {
                        Text(text = objection.message, style = LensTheme.type.body, color = colors.text)
                        LensCaption(
                            stringResource(
                                when {
                                    objection.invalidated -> R.string.swarm_art_stale
                                    objection.resolved -> R.string.swarm_art_resolved
                                    else -> R.string.swarm_art_open
                                },
                            ),
                        )
                    }
                }
            }
            if (verdict == null && artifact.content.isNotBlank()) UseButtons(artifact.content, R.string.swarm_run_insert, onInsert, onContinue)
        }
    }
}

@Composable
private fun Screen(onBack: () -> Unit, modifier: Modifier, content: @Composable ColumnScope.() -> Unit) {
    val colors = LensTheme.colors
    Column(modifier = modifier.fillMaxSize()) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(start = 6.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            LensIconButton(
                painter = painterResource(R.drawable.ic_back),
                contentDescription = stringResource(R.string.action_back),
                onClick = onBack,
            )
            Text(
                text = stringResource(R.string.swarm_run_area),
                style = LensTheme.type.action,
                color = colors.textSecondary,
                modifier = Modifier.weight(1f),
            )
            LocalOpenHistory.current?.let { open ->
                LensIconButton(
                    painter = painterResource(R.drawable.ic_clock),
                    contentDescription = stringResource(R.string.action_open_history),
                    onClick = open,
                )
            }
        }
        Column(
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .imePadding()
                .padding(start = 20.dp, end = 20.dp, bottom = 14.dp),
            verticalArrangement = Arrangement.spacedBy(Gap),
            content = content,
        )
    }
}

@Composable
private fun Chips(run: SwarmRun) {
    // As referências A16 e A18 não têm chips; Paralelo mostra o modo e Teamwork, o marco.
    val total = milestones(run).size
    val side = when {
        run.plan.mode == SwarmMode.Parallel -> stringResource(run.plan.mode.label)
        run.plan.mode == SwarmMode.Teamwork && total > 0 ->
            stringResource(R.string.swarm_run_milestone, currentMilestone(run) + 1, total)
        else -> return
    }
    Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Gap)) {
        run.plan.projectName?.let { LensChip(label = it, icon = R.drawable.ic_nav_folder) }
        Spacer(Modifier.weight(1f))
        LensChip(label = side, icon = run.plan.mode.icon)
    }
}

/** Falhas, bloqueios e resultados incertos, com o motivo e a repetição só daquele ramo. */
@Composable
private fun Problems(run: SwarmRun, onRetry: (String) -> Unit) {
    val problems = setOf(SwarmTaskStatus.Failed, SwarmTaskStatus.Blocked, SwarmTaskStatus.Uncertain)
    run.plan.tasks.filter { taskStatus(run, it.id) in problems || stoppedByLimit(run, it.id) }.forEach { spec ->
        val status = taskStatus(run, spec.id)
        val code = run.tasks[spec.id]?.lastFailure
        val reason = when {
            stoppedByLimit(run, spec.id) -> R.string.swarm_fail_limit
            status == SwarmTaskStatus.Uncertain -> R.string.swarm_fail_uncertain
            status == SwarmTaskStatus.Blocked && code == null -> R.string.swarm_fail_dependency
            else -> failureText(code)
        }
        LensCard {
            Text(
                text = "${spec.title} · ${stringResource(status.label)}",
                style = LensTheme.type.action,
                color = LensTheme.colors.text,
            )
            Text(text = stringResource(reason), style = LensTheme.type.body, color = LensTheme.colors.text)
            if (canRetry(run, spec.id)) {
                Spacer(Modifier.height(Gap))
                LensSecondaryButton(
                    text = stringResource(R.string.swarm_run_retry, spec.title),
                    onClick = { onRetry(spec.id) },
                    icon = R.drawable.ic_send,
                    modifier = Modifier.testTag("swarm_retry_${spec.id}"),
                )
            }
        }
    }
}

@Composable
private fun FinalResult(run: SwarmRun, onInsert: (String) -> Unit, onContinue: ((String) -> Unit)?) {
    val text = run.finalSummary?.takeIf { it.isNotBlank() && run.status != SwarmTaskStatus.Running } ?: return
    val authors = finalAuthors(run).map { roleName(it.role, it.model()) }
    val debate = run.plan.mode == SwarmMode.Debate
    // No Debate o parecer já está na tela; aqui só entram autoria e botões.
    if (!debate) {
        LensSectionTitle(stringResource(R.string.swarm_run_final))
        SelectionContainer { Text(text = text, style = LensTheme.type.body, color = LensTheme.colors.text) }
    }
    if (authors.isNotEmpty()) LensCaption(stringResource(R.string.swarm_run_authors, authors.joinToString(", ")))
    val decided = debate && runState(run) != RunState.NeedsInput
    UseButtons(text, if (decided) R.string.swarm_run_decision else R.string.swarm_run_insert, onInsert, onContinue)
}

@Composable
private fun UseButtons(text: String, insertLabel: Int, onInsert: (String) -> Unit, onContinue: ((String) -> Unit)?) {
    LensPrimaryButton(
        text = stringResource(insertLabel),
        onClick = { onInsert(text) },
        icon = R.drawable.ic_check,
        modifier = Modifier.testTag("swarm_insert"),
    )
    if (onContinue != null) {
        LensSecondaryButton(
            text = stringResource(R.string.swarm_run_continue),
            onClick = { onContinue(text) },
            icon = R.drawable.ic_nav_chat,
        )
    }
}

@Composable
private fun Controls(run: SwarmRun, actions: SwarmRunActions) {
    var confirming by rememberSaveable(run.id) { mutableStateOf(false) }
    val running = run.status == SwarmTaskStatus.Running
    LensCaption(
        pluralStringResource(R.plurals.swarm_calls_used, run.plan.budget.maxCalls, run.callsSpent, run.plan.budget.maxCalls),
    )
    if (running) {
        LensSecondaryButton(
            text = stringResource(R.string.swarm_run_pause),
            onClick = actions.onPause,
            icon = R.drawable.ic_clock,
            modifier = Modifier.testTag("swarm_pause"),
        )
    }
    if (canResume(run)) {
        LensSecondaryButton(
            text = stringResource(R.string.swarm_run_resume),
            onClick = actions.onResume,
            icon = R.drawable.ic_send,
            modifier = Modifier.testTag("swarm_resume"),
        )
    }
    if (running || run.paused) {
        LensSecondaryButton(
            text = stringResource(R.string.swarm_run_cancel),
            onClick = actions.onCancel,
            icon = R.drawable.ic_close,
            modifier = Modifier.testTag("swarm_cancel"),
        )
    }
    LensSecondaryButton(
        text = stringResource(R.string.swarm_run_delete),
        onClick = { confirming = true },
        icon = R.drawable.ic_trash,
    )
    if (confirming) {
        AlertDialog(
            onDismissRequest = { confirming = false },
            title = { Text(stringResource(R.string.swarm_run_delete_title)) },
            text = { Text(stringResource(R.string.swarm_run_delete_body)) },
            confirmButton = {
                TextButton(onClick = {
                    confirming = false
                    actions.onDelete()
                }) { Text(stringResource(R.string.swarm_run_delete_confirm), color = LensTheme.colors.error) }
            },
            dismissButton = {
                TextButton(onClick = { confirming = false }) { Text(stringResource(R.string.action_cancel)) }
            },
        )
    }
}
