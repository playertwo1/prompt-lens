package io.github.playertwo1.promptlens.ui.swarm

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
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
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.swarm.ArtifactRef
import io.github.playertwo1.promptlens.swarm.SwarmArtifact
import io.github.playertwo1.promptlens.swarm.SwarmMode
import io.github.playertwo1.promptlens.swarm.SwarmRun
import io.github.playertwo1.promptlens.swarm.SwarmTaskStatus
import io.github.playertwo1.promptlens.swarm.Verdict
import io.github.playertwo1.promptlens.swarm.VerdictParser
import io.github.playertwo1.promptlens.swarm.canAddRound
import io.github.playertwo1.promptlens.ui.agent.ChevronIcon
import io.github.playertwo1.promptlens.ui.components.InlineMarks
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensChip
import io.github.playertwo1.promptlens.ui.components.LensFilterChip
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensMarkdown
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensSubHeader
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.components.LocalInlineMarks
import io.github.playertwo1.promptlens.ui.components.announces
import io.github.playertwo1.promptlens.ui.editor.LensScreenTitle
import io.github.playertwo1.promptlens.ui.editor.draftWords
import io.github.playertwo1.promptlens.ui.editor.newRanges
import io.github.playertwo1.promptlens.ui.theme.LensBrand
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
    /** A execução é de outro projeto: dá para ler, não para continuar. */
    val otherProject: Boolean = false,
)

/** Salvar o texto na Biblioteca. [diskFailed] avisa que a gravação no aparelho não deu certo. */
class SwarmSave(val save: (text: String) -> Boolean, val diskFailed: Boolean = false)

internal val Gap = 12.dp

/** Linha de uma execução para listas: modo, objetivo e estado. */
@Composable
fun SwarmRunRow(run: SwarmRun, onClick: () -> Unit, modifier: Modifier = Modifier) {
    LensListRow(
        headline = run.plan.goal,
        supporting = "${stringResource(run.plan.label)} · ${stringResource(runState(run).label)}",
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
    save: SwarmSave,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    onOpenSettings: () -> Unit = {},
) {
    val state = runState(run)
    val revised = isRevised(run)
    val done = run.plan.tasks.count { taskStatus(run, it.id) == SwarmTaskStatus.Completed }
    val progress = pluralStringResource(R.plurals.swarm_tasks_done, run.plan.tasks.size, done, run.plan.tasks.size)
    val announced = "${stringResource(state.label)}. $progress"
    Screen(onBack, onOpenSettings, modifier.testTag("swarm_run").announces(announced)) {
        Chips(run)
        LensScreenTitle(text = run.plan.goal)
        if (isPrivate) LensCaption(stringResource(R.string.swarm_run_private))
        state.note?.takeUnless { revised }?.let {
            LensNote(
                text = stringResource(it),
                borderColor = when (state) {
                    RunState.Complete -> LensTheme.colors.success
                    RunState.Failed, RunState.Refused -> LensTheme.colors.error
                    else -> LensTheme.colors.approval
                },
            )
        }
        val inFlight = stoppedInFlight(run)
        if (inFlight > 0) {
            LensNote(
                text = stringResource(R.string.swarm_note_in_flight, inFlight),
                borderColor = LensTheme.colors.approval,
            )
        }
        if (actions.otherProject) {
            LensNote(
                text = stringResource(R.string.swarm_run_other_project, run.plan.projectName.orEmpty()),
                borderColor = LensTheme.colors.approval,
            )
        }
        when (run.plan.mode) {
            SwarmMode.Parallel -> ParallelBody(run, onOpenArtifact)
            SwarmMode.Boost -> BoostBody(run, onOpenArtifact)
            SwarmMode.Teamwork -> if (revised) RevisedBody(run, onOpenArtifact) else TeamworkBody(run, onOpenArtifact)
            SwarmMode.Debate -> DebateBody(run, isPrivate, actions, onOpenArtifact)
        }
        Problems(run, actions)
        FinalResult(run, onInsert, onContinue, save)
        if (canAddRound(run) && !actions.otherProject) {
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
    save: SwarmSave,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    onOpenSettings: () -> Unit = {},
) {
    val colors = LensTheme.colors
    val artifact = findArtifact(run, ref)
    key(ref) {
        Screen(onBack, onOpenSettings, modifier) {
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
            // A revisão de uma rotina responde com os campos da etapa, não com o parecer do enxame.
            val isVerdict = artifact.authorRole.answersWithVerdict && run.plan.routine == null
            val verdict = if (isVerdict) VerdictParser.parse(artifact.content) else null
            val readable = readableOutput(run, artifact.content)
            val text = if (verdict == null) readable else verdict.summary
            if (verdict != null) {
                LensCard {
                    Text(text = stringResource(verdict.verdict.label), style = LensTheme.type.action, color = colors.text)
                    VerdictReasons(
                        verdict.objections,
                        verdict.question,
                        artifact.content.takeIf { verdict.verdict == Verdict.Invalid },
                    )
                }
            }
            val previous = if (verdict == null) previousVersion(run, artifact) else null
            if (previous != null) VersionSwitch(run, artifact, onOpenArtifact)
            if (!text.isNullOrBlank()) {
                val marks = remember(previous, colors) {
                    previous?.let { old ->
                        val words = draftWords(old.content)
                        InlineMarks(SpanStyle(background = LensBrand.Orange.copy(alpha = NEW_TEXT_ALPHA))) { newRanges(it, words) }
                    }
                }
                CompositionLocalProvider(LocalInlineMarks provides marks) {
                    SelectionContainer { LensMarkdown(text) }
                }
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
            if (verdict == null && artifact.content.isNotBlank()) UseButtons(readable, R.string.swarm_run_insert, onInsert, onContinue, save)
        }
    }
}

private const val NEW_TEXT_ALPHA = 0.3f

/** Todas as versões desta entrega, com o aviso do que o destaque quer dizer. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun VersionSwitch(run: SwarmRun, artifact: SwarmArtifact, onOpen: (ArtifactRef) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            artifactVersions(run, artifact.id).forEach { version ->
                val current = version.version == artifact.version
                LensFilterChip(
                    label = stringResource(R.string.swarm_art_version, version.version),
                    selected = current,
                    onClick = { if (!current) onOpen(version.ref()) },
                )
            }
        }
        previousVersion(run, artifact)?.let { LensCaption(stringResource(R.string.swarm_art_new_words, it.version)) }
    }
}

@Composable
private fun Screen(onBack: () -> Unit, onOpenSettings: () -> Unit, modifier: Modifier, content: @Composable ColumnScope.() -> Unit) {
    Column(modifier = modifier.fillMaxSize()) {
        LensSubHeader(title = stringResource(R.string.swarm_run_area), onBack = onBack, onOpenSettings = onOpenSettings)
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
    if (isRevised(run)) {
        // Na A19 o modo vem destacado à esquerda e o projeto à direita.
        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Gap)) {
            ModeChip(run.plan.mode)
            Spacer(Modifier.weight(1f))
            run.plan.projectName?.let { LensChip(label = it, icon = R.drawable.ic_nav_folder) }
        }
        return
    }
    // As referências A16 e A18 não têm chips; Paralelo mostra o modo e Teamwork, o marco.
    val total = milestones(run).size
    val side = when {
        // O nome da rotina não cabe ao lado do projeto.
        run.plan.routine != null -> stringResource(R.string.swarm_routine_section)
        run.plan.mode == SwarmMode.Parallel -> stringResource(run.plan.mode.label)
        run.plan.mode == SwarmMode.Teamwork && total > 0 ->
            stringResource(R.string.swarm_run_milestone, currentMilestone(run) + 1, total)
        else -> return
    }
    Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Gap)) {
        run.plan.projectName?.let { LensChip(label = it, icon = R.drawable.ic_nav_folder) }
        Spacer(Modifier.weight(1f))
        // Nas referências o marco usa o mesmo ícone do Enxame.
        LensChip(label = side, icon = R.drawable.ic_grid)
    }
}

@Composable
private fun ModeChip(mode: SwarmMode) {
    val accent = LensTheme.colors.accent
    val shape = LensTheme.shapes.control
    Row(
        modifier = Modifier
            .defaultMinSize(minHeight = 48.dp)
            .clip(shape)
            .background(accent.copy(alpha = 0.16f))
            .border(1.dp, accent.copy(alpha = 0.5f), shape)
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(painterResource(R.drawable.ic_grid), contentDescription = null, tint = accent, modifier = Modifier.size(18.dp))
        Text(text = stringResource(mode.label), style = LensTheme.type.action, color = accent)
    }
}

/** Falhas, bloqueios e resultados incertos, com o motivo e a repetição só daquele ramo. */
@Composable
private fun Problems(run: SwarmRun, actions: SwarmRunActions) {
    val problems = setOf(SwarmTaskStatus.Failed, SwarmTaskStatus.Blocked, SwarmTaskStatus.Uncertain)
    run.plan.tasks.filter { taskStatus(run, it.id) in problems || stoppedByLimit(run, it.id) }
        // No Teamwork, marco que só espera o anterior já tem o aviso próprio no corpo.
        .filterNot {
            run.plan.mode == SwarmMode.Teamwork &&
                taskStatus(run, it.id) == SwarmTaskStatus.Blocked &&
                run.tasks[it.id]?.lastFailure == null
        }
        .forEach { spec ->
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
                if (canRetry(run, spec.id) && !actions.otherProject) {
                    Spacer(Modifier.height(Gap))
                    LensSecondaryButton(
                        text = stringResource(R.string.swarm_run_retry, spec.title),
                        onClick = { actions.onRetry(spec.id) },
                        icon = R.drawable.ic_send,
                        modifier = Modifier.testTag("swarm_retry_${spec.id}"),
                    )
                }
            }
        }
}

@Composable
private fun FinalResult(run: SwarmRun, onInsert: (String) -> Unit, onContinue: ((String) -> Unit)?, save: SwarmSave) {
    val summary = run.finalSummary?.takeIf { it.isNotBlank() && run.status != SwarmTaskStatus.Running } ?: return
    val text = readableOutput(run, summary)
    val authors = finalAuthors(run).map { roleName(it.role, it.model()) }
    val debate = run.plan.mode == SwarmMode.Debate
    val revised = isRevised(run)
    val decided = debate && runState(run) != RunState.NeedsInput
    val minority = run.minorityArguments.takeIf { it.isNotEmpty() }
        ?.let { "\n\n${stringResource(R.string.swarm_run_minority)}:\n" + it.joinToString("\n") { line -> "- $line" } }
    val usable = text.trimEnd() + minority.orEmpty()
    val label = when {
        revised -> R.string.swarm_run_continue_editor
        decided -> R.string.swarm_run_decision
        else -> R.string.swarm_run_insert
    }
    // No resultado revisado os botões vêm antes do texto, como na A19.
    if (revised) UseButtons(usable, label, onInsert, onContinue, save, R.drawable.ic_arrow_right)
    // No Debate o parecer já está na tela; aqui só entram autoria e botões.
    if (!debate) {
        LensSectionTitle(stringResource(R.string.swarm_run_final))
        SelectionContainer { LensMarkdown(text) }
    }
    if (authors.isNotEmpty()) LensCaption(stringResource(R.string.swarm_run_authors, authors.joinToString(", ")))
    if (!revised) {
        val sources = run.plan.context.map { it.name }
        if (sources.isNotEmpty()) LensCaption(stringResource(R.string.swarm_run_sources, sources.joinToString(", ")))
        UseButtons(usable, label, onInsert, onContinue, save)
    }
}

@Composable
private fun UseButtons(
    text: String,
    insertLabel: Int,
    onInsert: (String) -> Unit,
    onContinue: ((String) -> Unit)?,
    save: SwarmSave,
    insertIcon: Int = R.drawable.ic_check,
) {
    LensPrimaryButton(
        text = stringResource(insertLabel),
        onClick = { onInsert(text) },
        icon = insertIcon,
        modifier = Modifier.testTag("swarm_insert"),
    )
    SavePrompt(text, save)
    if (onContinue != null) {
        LensSecondaryButton(
            text = stringResource(R.string.swarm_run_continue),
            onClick = { onContinue(text) },
            icon = R.drawable.ic_nav_chat,
        )
    }
}

@Composable
private fun SavePrompt(text: String, save: SwarmSave) {
    // Nulo: ainda não tocou. Depois de salvo o botão desliga, para não gravar duas vezes.
    var saved by rememberSaveable(text) { mutableStateOf<Boolean?>(null) }
    LensSecondaryButton(
        text = stringResource(if (saved == true) R.string.swarm_run_prompt_saved else R.string.swarm_run_save_prompt),
        onClick = { if (saved != true) saved = save.save(text) },
        enabled = saved != true,
        icon = R.drawable.ic_nav_book,
        modifier = Modifier.testTag("swarm_save_prompt"),
    )
    val failed = saved == false || (saved == true && save.diskFailed)
    if (failed || saved == true) {
        LensNote(
            text = stringResource(if (failed) R.string.swarm_run_save_failed else R.string.swarm_run_saved_note),
            borderColor = if (failed) LensTheme.colors.error else LensTheme.colors.success,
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
    if (canResume(run) && !actions.otherProject) {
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
