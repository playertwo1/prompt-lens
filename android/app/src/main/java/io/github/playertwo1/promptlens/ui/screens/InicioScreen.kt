package io.github.playertwo1.promptlens.ui.screens

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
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
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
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
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensEmptyState
import io.github.playertwo1.promptlens.ui.components.LensMotion
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.components.LensWorkingIris
import io.github.playertwo1.promptlens.ui.components.drawIris
import io.github.playertwo1.promptlens.ui.components.rememberSystemReduceMotion
import io.github.playertwo1.promptlens.ui.editor.EditorPanel
import io.github.playertwo1.promptlens.ui.editor.ImproveFailure
import io.github.playertwo1.promptlens.ui.editor.LensContextStrip
import io.github.playertwo1.promptlens.ui.editor.LensRowDivider
import io.github.playertwo1.promptlens.ui.editor.LensScreenTitle
import io.github.playertwo1.promptlens.ui.editor.ReceivedTextContent
import io.github.playertwo1.promptlens.ui.editor.ResultContent
import io.github.playertwo1.promptlens.ui.editor.improveFailureMessage
import io.github.playertwo1.promptlens.ui.skills.LocalSkillHost
import io.github.playertwo1.promptlens.ui.swarm.LocalSwarmHost
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlin.math.min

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
    /** Envolve a passagem para o resultado (o obturador, no app). Precisa executar a ação recebida ao terminar. */
    revealResult: suspend (() -> Unit) -> Unit = { it() },
    /** Primeira abertura do app: a íris das boas-vindas fica no topo até a pessoa sair daqui com algo escrito. */
    welcome: Boolean = false,
    onWelcomed: () -> Unit = {},
) {
    val state by session.state.collectAsStateWithLifecycle()
    val done = state.operation is ImproveState.Done

    // Resultado pronto abre a tela cheia uma única vez por resultado.
    LaunchedEffect(done, state.resultPresented, expanded) {
        if (done && !state.resultPresented && !expanded) {
            revealResult {
                session.markResultPresented()
                onOpenResult()
            }
        }
    }

    val written = state.draft.text.isNotBlank()
    LaunchedEffect(written) { if (written) onWelcomed() }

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
                        welcome = welcome,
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
                    welcome = welcome,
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
    welcome: Boolean,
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
    // A falha traz a própria íris e o próprio título.
    if (operation !is ImproveState.Failed) {
        if (welcome) WelcomeIris()
        LensScreenTitle(
            text = stringResource(if (firstAccess) R.string.inicio_first_title else R.string.inicio_title),
        )
    }
    when (notice) {
        EditorNotice.StaleResultDiscarded -> LensNote(stringResource(R.string.notice_stale_result))
        EditorNotice.AttachmentsLost -> LensNote(stringResource(R.string.notice_attachments_lost))
        null -> Unit
    }
    // Falha e resultado pronto vêm antes do campo: abaixo do disco ficariam fora da vista.
    if (operation is ImproveState.Failed) {
        ImproveFailure(
            reason = operation.reason,
            onOpenAccounts = onOpenAccounts,
            onRetry = session::improve,
        )
        Spacer(Modifier.height(20.dp))
    }
    if (showResultLink && operation is ImproveState.Done) {
        ResultReadyRow(onClick = onOpenResult)
        Spacer(Modifier.height(12.dp))
    }
    EditorPanel(
        session = session,
        compact = false,
        onOpenModes = onOpenModes,
        onOpenAccounts = onOpenAccounts,
        connectFirst = true,
    )
    if (firstAccess) {
        FirstAccessRows(onOpenProjects = onOpenProjects, onOpenBalloon = onOpenBalloon)
    } else {
        ShortcutsRow()
    }
}

/** Tela 51: o texto em edição, a íris em movimento e cancelar. Sem dados falsos de etapa. */
@Composable
private fun RunningSection(draftText: String, onCancel: () -> Unit) {
    val colors = LensTheme.colors
    LensScreenTitle(text = stringResource(R.string.running_title))
    val stage = stringResource(R.string.running_stage)
    Column(modifier = Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
        LensWorkingIris(description = stage, modifier = Modifier.padding(vertical = 16.dp))
        Text(text = stage, style = LensTheme.type.caption, color = colors.textSecondary)
    }
    Spacer(Modifier.height(16.dp))
    LensCard {
        Text(text = draftText, style = LensTheme.type.body, color = colors.text)
    }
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

/** Primeiro acesso sem texto: atalhos iniciais para enxame, projeto e balão flutuante. */
@Composable
private fun FirstAccessRows(
    onOpenProjects: () -> Unit,
    onOpenBalloon: () -> Unit,
) {
    val openSwarm = LocalSwarmHost.current?.openStandalone
    LensSectionTitle(text = stringResource(R.string.inicio_start_here))
    if (openSwarm != null) {
        ActionRow(
            icon = R.drawable.ic_grid,
            title = stringResource(R.string.start_swarm_creator),
            supporting = stringResource(R.string.start_swarm_creator_detail),
            onClick = openSwarm,
        )
        LensRowDivider()
    }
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

/** Atalhos para o que já funciona; some quando a tela não tem os hosts de skills e enxame. */
@Composable
private fun ShortcutsRow() {
    val skills = LocalSkillHost.current?.openCatalog
    val swarm = LocalSwarmHost.current?.openFromEditor
    if (skills == null && swarm == null) return
    Row(
        modifier = Modifier.fillMaxWidth().padding(top = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(9.dp),
    ) {
        skills?.let { ShortcutButton(stringResource(R.string.shortcut_skills), R.drawable.ic_bolt, it) }
        swarm?.let { ShortcutButton(stringResource(R.string.shortcut_swarm), R.drawable.ic_grid, it) }
    }
}

@Composable
private fun RowScope.ShortcutButton(label: String, icon: Int, onClick: () -> Unit) {
    val colors = LensTheme.colors
    Row(
        modifier = Modifier
            .weight(1f)
            .heightIn(min = 49.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(colors.surface)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 8.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center,
    ) {
        Icon(painter = painterResource(icon), contentDescription = null, tint = colors.text, modifier = Modifier.size(18.dp))
        Spacer(Modifier.width(6.dp))
        Text(text = label, style = LensTheme.type.caption, color = colors.text)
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
    val hasResult = state.operation is ImproveState.Done ||
        (state.operation as? ImproveState.Running)?.previousResult != null
    if (hasResult) {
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

internal fun failureMessage(reason: FailureReason): Int = improveFailureMessage(reason)

/** Meia íris que nasce atrás do título e se abre na primeira vez. É só desenho: não é lida nem tocada. */
@Composable
private fun WelcomeIris() {
    val spec = LensMotion.dialSpec(rememberSystemReduceMotion())
    val open = remember { Animatable(0f) }
    LaunchedEffect(spec::class) { open.animateTo(1f, spec) }
    val path = remember { Path() }
    Canvas(Modifier.fillMaxWidth().height(100.dp).clipToBounds().clearAndSetSemantics {}) {
        val radius = min(size.width / 2, size.height)
        translate(top = size.height / 2) {
            drawIris(radius, radius * WELCOME_HOLE * open.value.coerceAtLeast(0f), WELCOME_TURN * open.value, path)
        }
    }
}

private const val WELCOME_HOLE = 0.5f
private const val WELCOME_TURN = 90f
