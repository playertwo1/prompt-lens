package io.github.playertwo1.promptlens.ui.overlay

import android.view.MotionEvent
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivityResultRegistryOwner
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.ActivityResultRegistryOwner
import androidx.activity.result.contract.ActivityResultContract
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.rememberUpdatedState
import androidx.core.app.ActivityOptionsCompat
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInteropFilter
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.graphics.Color
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AgentUseCases
import io.github.playertwo1.promptlens.editor.EditorNotice
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.EditorUiState
import io.github.playertwo1.promptlens.ui.agent.OverlayAgentTab
import io.github.playertwo1.promptlens.ui.components.LARGE_FONT_SCALE
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensProgress
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.rememberBrandIconPainter
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.editor.ImproveState
import io.github.playertwo1.promptlens.navigation.LensDestination
import io.github.playertwo1.promptlens.navigation.LensRoutes
import io.github.playertwo1.promptlens.overlay.BackAction
import io.github.playertwo1.promptlens.overlay.MoveDirection
import io.github.playertwo1.promptlens.overlay.OverlayActions
import io.github.playertwo1.promptlens.overlay.OverlayActivity
import io.github.playertwo1.promptlens.overlay.OverlayGeometry
import io.github.playertwo1.promptlens.overlay.OverlayLayout
import io.github.playertwo1.promptlens.overlay.OverlayPanelState
import io.github.playertwo1.promptlens.overlay.OverlayTab
import io.github.playertwo1.promptlens.overlay.OverlayWindowController
import io.github.playertwo1.promptlens.overlay.backAction
import io.github.playertwo1.promptlens.overlay.toOverlayActivity
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensEmptyState
import io.github.playertwo1.promptlens.ui.components.LensIconButton
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.editor.EditorPanel
import io.github.playertwo1.promptlens.ui.editor.ImproveErrorBanner
import io.github.playertwo1.promptlens.ui.editor.ResultContent
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import androidx.compose.ui.graphics.graphicsLayer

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
        OverlayLens(
            activity = activity,
            actions = controller,
            moveLabels = moveActionLabels(),
        )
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
 * Lente recolhida: 56 dp, alvo tocável inteiro. Toque simples expande; arrasto acima do touchSlop
 * move a lente e encaixa na borda mais próxima ao soltar.
 */
@Composable
fun OverlayLens(
    activity: OverlayActivity,
    actions: OverlayActions,
    moveLabels: List<Pair<String, MoveDirection>>,
    modifier: Modifier = Modifier,
) {
    val colors = LensTheme.colors
    val slop = LocalViewConfiguration.current.touchSlop
    val touch = remember { LensTouchState() }
    val stateLabel = stateLabel(activity)
    val lensDescription = stringResource(R.string.overlay_lens_cd)
    val expandLabel = stringResource(R.string.overlay_expand_cd)
    val moveActions = moveLabels.map { (label, direction) ->
        CustomAccessibilityAction(label) {
            actions.onMove(direction)
            true
        }
    }
    Box(
        modifier = modifier
            .size(56.dp)
            .clip(CircleShape)
            .background(colors.surface)
            .border(2.dp, colors.accent, CircleShape)
            .pointerInteropFilter { event -> handleLensTouch(touch, event, slop, actions) }
            .semantics(mergeDescendants = true) {
                contentDescription = lensDescription
                role = Role.Button
                stateDescription = stateLabel ?: expandLabel
                this.customActions = moveActions
                onClick(label = expandLabel) {
                    actions.onLensTap()
                    true
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            painter = painterResource(R.drawable.ic_lens),
            contentDescription = null,
            tint = Color.Unspecified,
            modifier = Modifier.size(36.dp),
        )
        if (activity != OverlayActivity.Idle) {
            ActivityBadge(activity = activity, modifier = Modifier.align(Alignment.BottomEnd))
        }
    }
}

/**
 * Ponto de estado: forma e cor diferentes, sem conteúdo do rascunho. Descrição por semantics.
 * Em andamento usa traço interrompido (sem animação, para respeitar movimento reduzido).
 */
@Composable
private fun ActivityBadge(activity: OverlayActivity, modifier: Modifier = Modifier) {
    val colors = LensTheme.colors
    val (background, glyph) = when (activity) {
        OverlayActivity.Running -> colors.activity to R.drawable.ic_overlay_badge_running
        OverlayActivity.Done -> colors.success to R.drawable.ic_check
        OverlayActivity.Failed -> colors.error to R.drawable.ic_close
        OverlayActivity.Idle -> return
    }
    Box(
        modifier = modifier
            .size(18.dp)
            .clip(CircleShape)
            .background(background),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            painter = painterResource(glyph),
            contentDescription = null,
            tint = colors.background,
            modifier = Modifier.size(12.dp),
        )
    }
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
    val fadeIn = remember { Animatable(0f) }
    LaunchedEffect(Unit) {
        // Entrada em 340 ms; sem animação quando o sistema reduz movimento.
        if (android.animation.ValueAnimator.areAnimatorsEnabled()) {
            fadeIn.animateTo(1f, tween(durationMillis = PANEL_ENTER_MS))
        } else {
            fadeIn.snapTo(1f)
        }
    }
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
            .graphicsLayer { alpha = fadeIn.value }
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
            } else if (done) {
                ResultContent(
                    session = session,
                    onAccepted = {},
                    compact = true,
                    agents = agents,
                    onSentToAgent = { actions.onSelectTab(OverlayTab.Agent) },
                )
            } else if (running) {
                OverlayRunningSection(
                    draftText = editor.draft.text,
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
                    onRetry = session::improve,
                )
            }
        }
    }
}

/** Visão somente leitura durante a melhoria no balão: prévia do rascunho, progresso e cancelar. */
@Composable
private fun OverlayRunningSection(draftText: String, onCancel: () -> Unit) {
    val colors = LensTheme.colors
    Text(
        text = stringResource(R.string.overlay_state_running),
        style = LensTheme.type.title,
        color = colors.text,
    )
    LensCard {
        Text(text = draftText, style = LensTheme.type.body, color = colors.text)
    }
    Text(
        text = stringResource(R.string.running_stage),
        style = LensTheme.type.caption,
        color = colors.textSecondary,
    )
    LensProgress(fraction = null)
    LensSecondaryButton(
        text = stringResource(R.string.action_cancel),
        onClick = onCancel,
        icon = R.drawable.ic_close,
    )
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
    val tint = if (selected) colors.accent else colors.textSecondary
    val clickModifier = if (isTab) {
        Modifier.selectable(selected = selected, role = Role.Tab, onClick = onClick)
    } else {
        Modifier.clickable(role = Role.Button, onClick = onClick)
    }
    val chipModifier = modifier
        .defaultMinSize(minHeight = 48.dp)
        .clip(shape)
        .background(if (selected) colors.accent.copy(alpha = 0.14f) else Color.Transparent)
        .border(1.dp, if (selected) colors.accent else colors.divider, shape)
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
    onRetry: () -> Unit,
) {
    when (activity) {
        OverlayActivity.Idle, OverlayActivity.Done -> Unit
        OverlayActivity.Running -> LensCaption(stringResource(R.string.overlay_state_running))
        OverlayActivity.Failed -> ImproveErrorBanner(
            reason = failure ?: FailureReason.Unexpected,
            onOpenAccounts = onOpenAccounts,
            onRetry = onRetry,
        )
    }
}

@Composable
private fun stateLabel(activity: OverlayActivity): String? = when (activity) {
    OverlayActivity.Idle -> null
    OverlayActivity.Running -> stringResource(R.string.overlay_state_running)
    OverlayActivity.Done -> stringResource(R.string.overlay_state_done)
    OverlayActivity.Failed -> stringResource(R.string.overlay_state_failed)
}

/**
 * Toques da lente. Usa coordenadas brutas da tela: a própria janela se move durante o arrasto, então
 * coordenadas locais oscilariam. Toque simples expande; arrasto acima do touchSlop move e encaixa ao soltar.
 */
private class LensTouchState {
    var downRawX = 0f
    var downRawY = 0f
    var dragging = false
}

private fun handleLensTouch(
    touch: LensTouchState,
    event: MotionEvent,
    slop: Float,
    actions: OverlayActions,
): Boolean {
    when (event.actionMasked) {
        MotionEvent.ACTION_DOWN -> {
            touch.downRawX = event.rawX
            touch.downRawY = event.rawY
            touch.dragging = false
        }
        MotionEvent.ACTION_MOVE -> {
            val dx = event.rawX - touch.downRawX
            val dy = event.rawY - touch.downRawY
            if (!touch.dragging && OverlayGeometry.isDrag(dx, dy, slop)) {
                touch.dragging = true
                actions.onLensDragStart()
            }
            if (touch.dragging) actions.onLensDrag(dx, dy)
        }
        MotionEvent.ACTION_UP -> {
            if (touch.dragging) actions.onLensDragEnd() else actions.onLensTap()
            touch.dragging = false
        }
        MotionEvent.ACTION_CANCEL -> {
            if (touch.dragging) actions.onLensDragEnd()
            touch.dragging = false
        }
    }
    return true
}

private const val PANEL_ENTER_MS = 340

/** Altura do painel que não é corpo: alça, cabeçalho, chips e espaçamentos. Teto do corpo = total - isto. */
private const val PANEL_CHROME_DP = 170
private const val PANEL_MIN_BODY_DP = 120
