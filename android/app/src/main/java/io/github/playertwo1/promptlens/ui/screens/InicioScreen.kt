package io.github.playertwo1.promptlens.ui.screens

import io.github.playertwo1.promptlens.ui.skills.LocalSkillHost
import io.github.playertwo1.promptlens.ui.swarm.LocalSwarmHost
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AgentUseCases
import io.github.playertwo1.promptlens.editor.EditorNotice
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.editor.ImproveState
import io.github.playertwo1.promptlens.editor.ReceivedChoice
import io.github.playertwo1.promptlens.ui.components.LensBrandHeader
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LARGE_FONT_SCALE
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensEmptyState
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensProgress
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.editor.EditorPanel
import io.github.playertwo1.promptlens.ui.editor.LensContextStrip
import io.github.playertwo1.promptlens.ui.editor.LensRowDivider
import io.github.playertwo1.promptlens.ui.editor.LensScreenTitle
import io.github.playertwo1.promptlens.ui.editor.ReceivedTextContent
import io.github.playertwo1.promptlens.ui.editor.ResultContent
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/**
 * Área Início. Tela 01 (escrever), 50 (primeiro acesso, rascunho vazio), 51 (melhoria em andamento).
 * Resultado pronto abre a tela 02 ao lado; em largura ampla [expanded] o resultado fica no painel direito.
 */
@Composable
fun InicioScreen(
    session: EditorSession,
    expanded: Boolean,
    onOpenSettings: () -> Unit,
    onOpenContext: () -> Unit,
    onOpenModes: () -> Unit,
    onOpenResult: () -> Unit,
    onOpenAccounts: () -> Unit,
    modifier: Modifier = Modifier,
    onOpenProjects: () -> Unit = {},
    onOpenBalloon: () -> Unit = onOpenSettings,
    agents: AgentUseCases? = null,
    onSentToAgent: (String) -> Unit = {},
    projectName: String? = null,
) {
    val state by session.state.collectAsStateWithLifecycle()
    val done = state.operation is ImproveState.Done

    // Resultado pronto abre a tela cheia uma única vez por resultado.
    LaunchedEffect(done, state.resultPresented, expanded) {
        if (done && !state.resultPresented && !expanded) {
            session.markResultPresented()
            onOpenResult()
        }
    }

    Column(modifier = modifier.fillMaxSize()) {
        LensBrandHeader(onOpenSettings = onOpenSettings)
        if (expanded) {
            Row(modifier = Modifier.fillMaxSize().weight(1f)) {
                Column(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxSize()
                        .verticalScroll(rememberScrollState())
                        .imePadding()
                        .padding(start = 20.dp, end = 20.dp, bottom = 14.dp),
                ) {
                    InicioEditorColumn(
                        session = session,
                        operation = state.operation,
                        notice = state.notice,
                        draftText = state.draft.text,
                        level = state.draft.level,
                        projectName = projectName,
                        onOpenContext = onOpenContext,
                        onOpenModes = onOpenModes,
                        onOpenAccounts = onOpenAccounts,
                        onOpenResult = onOpenResult,
                        showResultLink = false,
                        onOpenProjects = onOpenProjects,
                        onOpenBalloon = onOpenBalloon,
                    )
                }
                VerticalDivider(color = LensTheme.colors.divider)
                Column(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxSize()
                        .verticalScroll(rememberScrollState())
                        .padding(start = 20.dp, end = 20.dp, bottom = 14.dp),
                ) {
                    ResultPane(
                        session = session,
                        agents = agents,
                        onSentToAgent = onSentToAgent,
                    )
                }
            }
        } else {
            Column(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .imePadding()
                    .padding(start = 20.dp, end = 20.dp, bottom = 14.dp),
            ) {
                InicioEditorColumn(
                    session = session,
                    operation = state.operation,
                    notice = state.notice,
                    draftText = state.draft.text,
                    level = state.draft.level,
                    projectName = projectName,
                    onOpenContext = onOpenContext,
                    onOpenModes = onOpenModes,
                    onOpenAccounts = onOpenAccounts,
                    onOpenResult = onOpenResult,
                    showResultLink = true,
                    onOpenProjects = onOpenProjects,
                    onOpenBalloon = onOpenBalloon,
                )
            }
        }
    }
}

@Composable
private fun InicioEditorColumn(
    session: EditorSession,
    operation: ImproveState,
    notice: EditorNotice?,
    draftText: String,
    level: Int,
    projectName: String?,
    onOpenContext: () -> Unit,
    onOpenModes: () -> Unit,
    onOpenAccounts: () -> Unit,
    onOpenResult: () -> Unit,
    showResultLink: Boolean,
    onOpenProjects: () -> Unit,
    onOpenBalloon: () -> Unit,
) {
    LensContextStrip(level = level, onOpenContext = onOpenContext, projectName = projectName)
    if (operation is ImproveState.Running) {
        RunningSection(draftText = draftText, onCancel = session::cancel)
        return
    }
    val received = session.state.collectAsStateWithLifecycle().value.received
    if (received != null) {
        // Texto recebido por compartilhamento: a escolha vem antes de qualquer edição (nunca melhora sozinho).
        ReceivedTextContent(
            text = received.text,
            onReplace = { session.resolveReceived(ReceivedChoice.Replace) },
            onAppend = { session.resolveReceived(ReceivedChoice.Append) },
            onCancel = { session.resolveReceived(ReceivedChoice.Cancel) },
        )
        return
    }
    val firstAccess = draftText.isBlank()
    LensScreenTitle(
        text = stringResource(if (firstAccess) R.string.inicio_first_title else R.string.inicio_title),
    )
    when (notice) {
        EditorNotice.StaleResultDiscarded -> LensNote(stringResource(R.string.notice_stale_result))
        EditorNotice.AttachmentsLost -> LensNote(stringResource(R.string.notice_attachments_lost))
        null -> Unit
    }
    EditorPanel(
        session = session,
        compact = false,
        onOpenModes = onOpenModes,
        onOpenAccounts = onOpenAccounts,
        connectFirst = firstAccess,
    )
    if (operation is ImproveState.Failed) {
        Spacer(Modifier.height(12.dp))
        LensNote(stringResource(failureMessage(operation.reason)))
    }
    if (showResultLink && operation is ImproveState.Done) {
        Spacer(Modifier.height(12.dp))
        ResultReadyRow(onClick = onOpenResult)
    }
    if (firstAccess) {
        FirstAccessRows(onOpenProjects = onOpenProjects, onOpenBalloon = onOpenBalloon)
    } else {
        ShortcutsRow()
    }
}

/** Tela 51: o texto em edição, progresso indeterminado e cancelar. Sem dados falsos de etapa. */
@Composable
private fun RunningSection(draftText: String, onCancel: () -> Unit) {
    val colors = LensTheme.colors
    LensScreenTitle(text = stringResource(R.string.running_title))
    LensCard {
        Text(text = draftText, style = LensTheme.type.body, color = colors.text)
    }
    Spacer(Modifier.height(20.dp))
    Text(
        text = stringResource(R.string.running_stage),
        style = LensTheme.type.caption,
        color = colors.textSecondary,
    )
    Spacer(Modifier.height(8.dp))
    LensProgress(fraction = null)
    Spacer(Modifier.height(16.dp))
    LensSecondaryButton(
        text = stringResource(R.string.action_cancel),
        onClick = onCancel,
        icon = R.drawable.ic_close,
    )
}

@Composable
private fun ResultReadyRow(onClick: () -> Unit) {
    val colors = LensTheme.colors
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .defaultMinSize(minHeight = 56.dp)
            .clip(RoundedCornerShape(14.dp))
            .clickable(role = Role.Button, onClick = onClick)
            .padding(vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LensTile(icon = R.drawable.ic_spark, tint = colors.accent)
        Spacer(Modifier.width(13.dp))
        Column(modifier = Modifier.weight(1f)) {
            Text(text = stringResource(R.string.result_ready_title), style = LensTheme.type.action, color = colors.text)
            LensCaption(stringResource(R.string.result_ready_detail))
        }
    }
}

/** Primeiro acesso sem texto: atalhos iniciais para projeto e balão flutuante. */
@Composable
private fun FirstAccessRows(
    onOpenProjects: () -> Unit,
    onOpenBalloon: () -> Unit,
) {
    LensSectionTitle(text = stringResource(R.string.inicio_start_here))
    ActionRow(
        icon = R.drawable.ic_nav_folder,
        title = stringResource(R.string.start_select_project),
        supporting = stringResource(R.string.start_select_project_detail),
        onClick = onOpenProjects,
    )
    LensRowDivider()
    ActionRow(
        icon = R.drawable.ic_spark,
        title = stringResource(R.string.start_balloon),
        supporting = stringResource(R.string.start_balloon_detail),
        onClick = onOpenBalloon,
    )
}

/** Linha de primeiro acesso com ação real (navega para outra área). */
@Composable
private fun ActionRow(icon: Int, title: String, supporting: String, onClick: () -> Unit) {
    val colors = LensTheme.colors
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .defaultMinSize(minHeight = 64.dp)
            .clip(RoundedCornerShape(14.dp))
            .clickable(role = Role.Button, onClick = onClick)
            .padding(vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LensTile(icon = icon, tint = colors.accent)
        Spacer(Modifier.width(13.dp))
        Column(modifier = Modifier.weight(1f)) {
            Text(text = title, style = LensTheme.type.action, color = colors.text)
            LensCaption(supporting)
        }
    }
}

/** Capturar ainda não existe: desabilitado, com o motivo no nome acessível. */
@Composable
private fun ShortcutsRow() {
    val colors = LensTheme.colors
    val reason = stringResource(R.string.shortcut_unavailable_reason)
    Column {
        Spacer(Modifier.height(14.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(9.dp),
        ) {
            ShortcutButton(stringResource(R.string.shortcut_capture), R.drawable.ic_scan, reason)
            val host = LocalSkillHost.current
            ShortcutButton(stringResource(R.string.shortcut_skills), R.drawable.ic_bolt, reason, onClick = host?.openCatalog)
            val swarm = LocalSwarmHost.current
            ShortcutButton(stringResource(R.string.shortcut_swarm), R.drawable.ic_grid, reason, onClick = swarm?.openFromEditor)
        }
        Spacer(Modifier.height(8.dp))
        LensCaption(stringResource(R.string.shortcut_unavailable_note), color = colors.textSecondary)
    }
}

@Composable
private fun RowScope.ShortcutButton(label: String, icon: Int, reason: String, onClick: (() -> Unit)? = null) {
    val colors = LensTheme.colors
    val tint = if (onClick == null) colors.control else colors.text
    val largeFont = LocalConfiguration.current.fontScale >= LARGE_FONT_SCALE
    val modifier = Modifier
        .weight(1f)
        .heightIn(min = 49.dp)
        .clip(RoundedCornerShape(14.dp))
        .background(colors.surface)
        .then(
            if (onClick == null) {
                Modifier.semantics { contentDescription = "$label. $reason"; disabled() }
            } else {
                Modifier.clickable(role = Role.Button, onClick = onClick)
            },
        )
        .padding(horizontal = 8.dp, vertical = 6.dp)
    val iconView: @Composable () -> Unit = {
        Icon(
            painter = painterResource(icon),
            contentDescription = null,
            tint = tint,
            modifier = Modifier.size(18.dp),
        )
    }
    // Com fonte grande o rótulo empilha sob o ícone e pode quebrar em duas linhas, sem cortar palavras.
    if (largeFont) {
        Column(
            modifier = modifier,
            verticalArrangement = Arrangement.Center,
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            iconView()
            Spacer(Modifier.height(4.dp))
            Text(
                text = label,
                style = LensTheme.type.caption,
                color = tint,
                textAlign = TextAlign.Center,
                maxLines = 2,
            )
        }
    } else {
        Row(
            modifier = modifier.height(49.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.Center,
        ) {
            iconView()
            Spacer(Modifier.width(6.dp))
            Text(text = label, style = LensTheme.type.caption, color = tint, maxLines = 1)
        }
    }
}

/** Painel direito da largura ampla: resultado quando pronto, ou estado vazio honesto. */
@Composable
private fun ResultPane(
    session: EditorSession,
    agents: AgentUseCases?,
    onSentToAgent: (String) -> Unit,
) {
    val state by session.state.collectAsStateWithLifecycle()
    if (state.operation is ImproveState.Done) {
        ResultContent(
            session = session,
            onAccepted = {},
            agents = agents,
            onSentToAgent = onSentToAgent,
        )
    } else {
        LensEmptyState(
            icon = R.drawable.ic_spark,
            title = stringResource(R.string.result_empty_title),
            body = stringResource(R.string.result_empty_body),
        )
    }
}

internal fun failureMessage(reason: FailureReason): Int = when (reason) {
    FailureReason.NoProvider -> R.string.failure_no_provider
    FailureReason.Unexpected -> R.string.failure_unexpected
    FailureReason.RedactionFailed -> R.string.failure_redaction
    FailureReason.ReauthRequired -> R.string.failure_reauth
    FailureReason.UsageLimit -> R.string.failure_usage_limit
    FailureReason.Offline -> R.string.failure_offline
    FailureReason.Forbidden -> R.string.failure_forbidden
    FailureReason.ServiceUnavailable -> R.string.failure_service
    FailureReason.ModelRemoved -> R.string.contas_model_removed
    FailureReason.Refused -> R.string.failure_refused
    FailureReason.OutputLimit -> R.string.failure_output_limit
    FailureReason.RequestTooLarge -> R.string.failure_request_too_large
    FailureReason.ChosenUnavailable -> R.string.failure_chosen_unavailable
    FailureReason.SourceBlocked -> R.string.source_send_blocked
    FailureReason.SourceUnconfirmed -> R.string.source_send_unconfirmed
    FailureReason.OriginsChanged -> R.string.origins_changed_review
}
