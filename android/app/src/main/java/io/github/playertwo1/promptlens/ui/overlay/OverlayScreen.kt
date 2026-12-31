package io.github.playertwo1.promptlens.ui.overlay

import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivityResultRegistryOwner
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.ActivityResultRegistryOwner
import androidx.activity.result.contract.ActivityResultContract
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.movableContentOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.app.ActivityOptionsCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AgentUseCases
import io.github.playertwo1.promptlens.editor.EditorNotice
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.EditorUiState
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.editor.ImproveState
import io.github.playertwo1.promptlens.navigation.LensDestination
import io.github.playertwo1.promptlens.navigation.LensRoutes
import io.github.playertwo1.promptlens.overlay.BackAction
import io.github.playertwo1.promptlens.overlay.MoveDirection
import io.github.playertwo1.promptlens.overlay.OverlayActions
import io.github.playertwo1.promptlens.overlay.OverlayActivity
import io.github.playertwo1.promptlens.overlay.OverlayLayout
import io.github.playertwo1.promptlens.overlay.OverlayPanelState
import io.github.playertwo1.promptlens.overlay.OverlayTab
import io.github.playertwo1.promptlens.overlay.OverlayWindowController
import io.github.playertwo1.promptlens.overlay.backAction
import io.github.playertwo1.promptlens.overlay.toOverlayActivity
import io.github.playertwo1.promptlens.ui.agent.OverlayAgentTab
import io.github.playertwo1.promptlens.ui.components.LARGE_FONT_SCALE
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensIconButton
import io.github.playertwo1.promptlens.ui.components.LensMotion
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensWorkingIris
import io.github.playertwo1.promptlens.ui.components.PartialText
import io.github.playertwo1.promptlens.ui.components.rememberBrandIconPainter
import io.github.playertwo1.promptlens.ui.components.rememberSystemReduceMotion
import io.github.playertwo1.promptlens.ui.editor.EditorPanel
import io.github.playertwo1.promptlens.ui.editor.ImproveErrorBanner
import io.github.playertwo1.promptlens.ui.editor.ResultContent
import io.github.playertwo1.promptlens.ui.theme.LensBrand
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/**
 * Conteúdo da janela do balão: recolhido (lente) ou expandido (painel). Lê o estado do
 * [OverlayWindowController] e o [EditorSession] único do processo; não guarda nada próprio.
 */
@Composable
fun OverlayScreen(controller: OverlayWindowController, session: EditorSession, agents: AgentUseCases) {
    val panel by controller.panel.collectAsStateWithLifecycle()
    val layout by controller.layout.collectAsStateWithLifecycle()
    val editor by session.state.collectAsStateWithLifecycle()
    val sessions by agents.store.sessions.collectAsStateWithLifecycle()
    // Ponto de estado da lente: também mostra atividade de uma resposta do agente.
    val agentRunning = sessions.any { it.activeRequestId != null }
    val activity = if (agentRunning && editor.operation !is ImproveState.Running) {
        OverlayActivity.Running
    } else {
        editor.operation.toOverlayActivity()
    }

    val keyboard = LocalSoftwareKeyboardController.current
    val focusManager = LocalFocusManager.current
    val imeVisible = WindowInsets.isImeVisible
    LaunchedEffect(imeVisible) { controller.onImeChanged(imeVisible) }

    // Voltar: primeiro fecha o teclado; depois recolhe. Recolhido, a tecla não é interceptada.
    BackHandler(enabled = panel.backAction() != BackAction.PassThrough) {
        when (panel.backAction()) {
            BackAction.HideKeyboard -> {
                focusManager.clearFocus()
                keyboard?.hide()
            }
            BackAction.Collapse -> controller.onCollapse()
            BackAction.PassThrough -> Unit
        }
    }

    if (panel.expanded) {
        // A janela do balão não é uma Activity: anexos do editor (seletor de arquivos) abrem o app.
        OverlayActivityRegistry(onRequest = { controller.onOpenApp(LensDestination.Inicio.id) }) {
            OverlayPanel(
                panel = panel,
                layout = layout,
                session = session,
                activity = activity,
                editor = editor,
                actions = controller,
                agents = agents,
            )
        }
    } else {
        val petalWindow by controller.petalWindow.collectAsStateWithLifecycle()
        val anchor by controller.anchor.collectAsStateWithLifecycle()
        val window = petalWindow.takeIf { panel.petals }
        // A mesma lente nos dois casos: o dedo que a segurou ainda está nela quando as pétalas abrem.
        val lens = remember(controller) {
            movableContentOf { modifier: Modifier, current: OverlayActivity, open: Boolean ->
                OverlayLens(current, controller, moveActionLabels(), modifier, open)
            }
        }
        if (window == null) {
            lens(Modifier, activity, false)
        } else {
            OverlayPetals(window, anchor.side, controller) { modifier -> lens(modifier, activity, true) }
        }
    }
}

@Composable
private fun moveActionLabels(): List<Pair<String, MoveDirection>> = listOf(
    stringResource(R.string.overlay_move_left) to MoveDirection.Left,
    stringResource(R.string.overlay_move_right) to MoveDirection.Right,
    stringResource(R.string.overlay_move_up) to MoveDirection.Up,
    stringResource(R.string.overlay_move_down) to MoveDirection.Down,
)

/**
 * Fornece o registro de resultados de Activity que componentes como o seletor de arquivos do
 * editor exigem. Na janela do balão não há Activity para receber o resultado: qualquer pedido
 * é encaminhado para [onRequest] (abrir o app) em vez de falhar a composição.
 */
@Composable
private fun OverlayActivityRegistry(onRequest: () -> Unit, content: @Composable () -> Unit) {
    val currentRequest by rememberUpdatedState(onRequest)
    val owner = remember {
        object : ActivityResultRegistryOwner {
            override val activityResultRegistry: ActivityResultRegistry = object : ActivityResultRegistry() {
                override fun <I, O> onLaunch(
                    requestCode: Int,
                    contract: ActivityResultContract<I, O>,
                    input: I,
                    options: ActivityOptionsCompat?,
                ) {
                    currentRequest()
                }
            }
        }
    }
    CompositionLocalProvider(LocalActivityResultRegistryOwner provides owner, content = content)
}

/**
 * Painel expandido: alça, cabeçalho com a marca do app e recolher, três chips (Melhorar, Agente, Expandir)
 * e o corpo. Com melhoria pronta o corpo é o resultado (Usar, Copiar, Voltar ao original).
 * O corpo tem teto de altura próprio em dp: a rolagem nunca recebe altura infinita, mesmo dentro da janela.
 */
@Composable
private fun OverlayPanel(
    panel: OverlayPanelState,
    layout: OverlayLayout,
    session: EditorSession,
    activity: OverlayActivity,
    editor: EditorUiState,
    actions: OverlayActions,
    agents: AgentUseCases,
) {
    val colors = LensTheme.colors
    val currentSessionId by agents.store.currentSessionId.collectAsStateWithLifecycle()
    val shape = LensTheme.shapes.panel
    val running = editor.operation is ImproveState.Running
    val done = editor.operation is ImproveState.Done
    val failure = (editor.operation as? ImproveState.Failed)?.reason
    val enter = remember { Animatable(0f) }
    val enterSpec = LensMotion.irisSpec(rememberSystemReduceMotion())
    LaunchedEffect(Unit) { enter.animateTo(1f, enterSpec) }
    val isImprove = panel.tab == OverlayTab.Improve
    // Melhoria pronta abre o resultado no app; agente abre a área Agentes; o resto abre o Início.
    val expandRoute = when {
        !isImprove -> currentSessionId?.let { LensRoutes.conversaRoute(it) } ?: LensDestination.Agentes.id
        done -> LensRoutes.RESULT
        else -> LensDestination.Inicio.id
    }
    val maxHeight = layout.panelMaxHeightDp.coerceAtLeast(1).dp
    val bodyMaxHeight = (layout.panelMaxHeightDp - PANEL_CHROME_DP).coerceAtLeast(PANEL_MIN_BODY_DP).dp
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(max = maxHeight)
            .graphicsLayer {
                // Sobe da base e cresce até o tamanho final.
                alpha = (enter.value * 2f).coerceIn(0f, 1f)
                val scale = (ENTER_SCALE + (1f - ENTER_SCALE) * enter.value).coerceAtMost(1f)
                scaleX = scale
                scaleY = scale
                transformOrigin = TransformOrigin(0.5f, 1f)
            }
            .clip(shape)
            .background(colors.navigation)
            .border(1.dp, colors.divider, shape)
            .padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 14.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // Alça decorativa: o painel se recolhe pelo botão de fechar ou por Voltar.
        Box(
            modifier = Modifier
                .align(Alignment.CenterHorizontally)
                .width(36.dp)
                .height(4.dp)
                .clip(CircleShape)
                .background(colors.control),
        )
        Row(verticalAlignment = Alignment.CenterVertically) {
            Image(
                painter = rememberBrandIconPainter(40.dp),
                contentDescription = null,
                modifier = Modifier
                    .size(40.dp)
                    .clip(RoundedCornerShape(12.dp)),
            )
            Spacer(Modifier.width(10.dp))
            Text(
                text = stringResource(R.string.app_name),
                style = LensTheme.type.appName,
                color = colors.text,
                modifier = Modifier.weight(1f),
            )
            LensIconButton(
                painter = painterResource(R.drawable.ic_close),
                contentDescription = stringResource(R.string.overlay_collapse_cd),
                onClick = { actions.onCollapse() },
                tint = colors.text,
            )
        }
        Row(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            OverlayChip(
                label = stringResource(R.string.overlay_tab_improve),
                icon = R.drawable.ic_spark,
                selected = isImprove,
                isTab = true,
                onClick = { actions.onSelectTab(OverlayTab.Improve) },
                modifier = Modifier.weight(1f),
            )
            OverlayChip(
                label = stringResource(R.string.overlay_tab_agent),
                icon = R.drawable.ic_nav_chat,
                selected = !isImprove,
                isTab = true,
                onClick = { actions.onSelectTab(OverlayTab.Agent) },
                modifier = Modifier.weight(1f),
            )
            OverlayChip(
                label = stringResource(R.string.overlay_expand_label),
                icon = R.drawable.ic_overlay_expand,
                selected = false,
                isTab = false,
                onClick = { actions.onOpenApp(expandRoute) },
                modifier = Modifier.weight(1f),
            )
        }
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(max = bodyMaxHeight)
                .verticalScroll(rememberScrollState())
                .imePadding(),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (!isImprove) {
                OverlayAgentTab(
                    useCases = agents,
                    onOpenAccounts = { actions.onOpenApp(LensRoutes.CONTAS) },
                    maxHeight = bodyMaxHeight,
                )
            } else if (done || (editor.operation as? ImproveState.Running)?.previousResult != null) {
                ResultContent(
                    session = session,
                    onAccepted = {},
                    compact = true,
                    agents = agents,
                    onSentToAgent = { actions.onSelectTab(OverlayTab.Agent) },
                )
            } else if (running) {
                val partial by session.partial.collectAsStateWithLifecycle()
                OverlayRunningSection(
                    draftText = editor.draft.text,
                    partial = partial,
                    onCancel = session::cancel,
                )
            } else {
                when (editor.notice) {
                    EditorNotice.StaleResultDiscarded -> LensNote(stringResource(R.string.notice_stale_result))
                    EditorNotice.AttachmentsLost -> LensNote(stringResource(R.string.notice_attachments_lost))
                    null -> Unit
                }
                EditorPanel(
                    session = session,
                    compact = true,
                    onOpenModes = { actions.onOpenApp(LensRoutes.MODES) },
                    onOpenAccounts = { actions.onOpenApp(LensRoutes.CONTAS) },
                    connectFirst = true,
                )
                ActivityNote(
                    activity = activity,
                    failure = failure,
                    onOpenAccounts = { actions.onOpenApp(LensRoutes.CONTAS) },
                    onOpenContext = { actions.onOpenApp(LensRoutes.CONTEXT) },
                    onOpenModes = { actions.onOpenApp(LensRoutes.MODES) },
                    onRetry = session::improve,
                    onDismiss = session::dismissFailure,
                )
            }
        }
    }
}

/** Visão somente leitura durante a melhoria no balão: prévia do rascunho, progresso e cancelar. */
@Composable
private fun OverlayRunningSection(draftText: String, partial: String, onCancel: () -> Unit) {
    val colors = LensTheme.colors
    Text(
        text = stringResource(R.string.overlay_state_running),
        style = LensTheme.type.title,
        color = colors.text,
    )
    val stage = stringResource(R.string.running_stage)
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        LensWorkingIris(description = stage, size = 64.dp)
        Text(text = stage, style = LensTheme.type.caption, color = colors.textSecondary)
    }
    LensSecondaryButton(
        text = stringResource(R.string.action_cancel),
        onClick = onCancel,
        icon = R.drawable.ic_close,
    )
    if (partial.isNotBlank()) {
        PartialText(partial)
    } else {
        LensCard {
            Text(text = draftText, style = LensTheme.type.body, color = colors.text)
        }
    }
}

/** Chip com rótulo e ícone (design 37). Selecionado ganha o tom de destaque. Altura de alvo: 48 dp. */
@Composable
private fun OverlayChip(
    label: String,
    icon: Int,
    selected: Boolean,
    isTab: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LensTheme.colors
    val largeFont = LocalConfiguration.current.fontScale >= LARGE_FONT_SCALE
    val shape = if (largeFont) RoundedCornerShape(14.dp) else RoundedCornerShape(50)
    val tint = if (selected) LensBrand.Ink else colors.textSecondary
    val clickModifier = if (isTab) {
        Modifier.selectable(selected = selected, role = Role.Tab, onClick = onClick)
    } else {
        Modifier.clickable(role = Role.Button, onClick = onClick)
    }
    val chipModifier = modifier
        .defaultMinSize(minHeight = 48.dp)
        .clip(shape)
        .background(if (selected) LensBrand.Orange else Color.Transparent)
        .border(1.dp, if (selected) LensBrand.Orange else colors.divider, shape)
        .then(clickModifier)
        .padding(horizontal = if (largeFont) 8.dp else 10.dp, vertical = if (largeFont) 6.dp else 0.dp)
    val iconView: @Composable () -> Unit = {
        Icon(
            painter = painterResource(icon),
            contentDescription = null,
            tint = tint,
            modifier = Modifier.size(16.dp),
        )
    }
    if (largeFont) {
        Column(
            modifier = chipModifier,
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
                overflow = TextOverflow.Ellipsis,
            )
        }
    } else {
        Row(
            modifier = chipModifier,
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.Center,
        ) {
            iconView()
            Spacer(Modifier.width(6.dp))
            Text(
                text = label,
                style = LensTheme.type.caption,
                color = tint,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** Texto de estado do painel: ponto de atividade com descrição, sem o conteúdo da melhoria. */
@Composable
private fun ActivityNote(
    activity: OverlayActivity,
    failure: FailureReason?,
    onOpenAccounts: () -> Unit,
    onOpenContext: () -> Unit,
    onOpenModes: () -> Unit,
    onRetry: () -> Unit,
    onDismiss: () -> Unit,
) {
    when (activity) {
        OverlayActivity.Idle, OverlayActivity.Done -> Unit
        OverlayActivity.Running -> LensCaption(stringResource(R.string.overlay_state_running))
        OverlayActivity.Failed -> ImproveErrorBanner(
            reason = failure ?: FailureReason.Unexpected,
            onOpenAccounts = onOpenAccounts,
            onRetry = onRetry,
            onOpenContext = onOpenContext,
            onOpenModes = onOpenModes,
            onDismiss = onDismiss,
        )
    }
}

private const val ENTER_SCALE = 0.86f

/** Altura do painel que não é corpo: alça, cabeçalho, chips e espaçamentos. Teto do corpo = total - isto. */
private const val PANEL_CHROME_DP = 170
private const val PANEL_MIN_BODY_DP = 120
