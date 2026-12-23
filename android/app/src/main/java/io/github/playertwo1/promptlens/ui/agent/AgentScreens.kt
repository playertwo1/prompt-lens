package io.github.playertwo1.promptlens.ui.agent

import io.github.playertwo1.promptlens.ui.components.announces
import io.github.playertwo1.promptlens.ui.skills.SkillView
import io.github.playertwo1.promptlens.ui.skills.SkillPicker
import io.github.playertwo1.promptlens.ui.skills.LocalSkillHost
import io.github.playertwo1.promptlens.ui.skills.InterviewPanel
import io.github.playertwo1.promptlens.ui.skills.ActiveSkillBar
import io.github.playertwo1.promptlens.ui.skills.InstructionOriginsSection
import io.github.playertwo1.promptlens.ui.skills.SectionConflictBanner
import io.github.playertwo1.promptlens.ui.skills.SkillSectionCustomizationPanel
import io.github.playertwo1.promptlens.ui.swarm.LocalSwarmHost
import android.content.ActivityNotFoundException
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.PromptLensApp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentAccount
import io.github.playertwo1.promptlens.agent.AgentAdapter
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.agent.AgentUseCases
import io.github.playertwo1.promptlens.agent.canResend
import io.github.playertwo1.promptlens.agent.history.HistoryStatus
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.ChatTarget
import io.github.playertwo1.promptlens.agent.LoginCoordinator
import io.github.playertwo1.promptlens.agent.LoginState
import io.github.playertwo1.promptlens.agent.ModelsResult
import io.github.playertwo1.promptlens.agent.Capability
import io.github.playertwo1.promptlens.agent.PrepareOutcome
import io.github.playertwo1.promptlens.agent.PreparedChatSend
import io.github.playertwo1.promptlens.agent.anthropic.AnthropicApiAdapter
import io.github.playertwo1.promptlens.agent.codex.CodexAdapter
import io.github.playertwo1.promptlens.agent.DisconnectResult
import io.github.playertwo1.promptlens.agent.FunctionChoice
import io.github.playertwo1.promptlens.agent.SendOutcome
import io.github.playertwo1.promptlens.agent.UnavailableProvider
import io.github.playertwo1.promptlens.ui.project.RowArrow
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensEmptyState
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensProgress
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensSegmented
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.editor.LensRowDivider
import io.github.playertwo1.promptlens.ui.keyboardFillsWindow
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/**
 * Conversa (tela 06). Ocupa a altura útil: a lista rola e o campo fica acima do teclado. Sem sessão com
 * esse id, mostra estado vazio em vez de criar uma conversa nova.
 */
@Composable
fun ConversaContent(
    useCases: AgentUseCases,
    sessionId: String,
    onOpenAccounts: () -> Unit,
    onClosed: () -> Unit = {},
) {
    val store = useCases.store
    val sessions by store.sessions.collectAsStateWithLifecycle()
    val session = sessions.firstOrNull { it.id == sessionId }
    // A sessão pode chegar depois da tela, quando o histórico termina de abrir.
    LaunchedEffect(sessionId, session != null) { store.select(sessionId) }
    val status by store.historyStatus.collectAsStateWithLifecycle()
    if (session == null && status == HistoryStatus.Loading) {
        LensProgress(fraction = null)
        LensCaption(stringResource(R.string.history_loading))
        return
    }
    if (session == null) {
        LensEmptyState(
            icon = R.drawable.ic_nav_chat,
            title = stringResource(R.string.agents_not_found),
            body = stringResource(R.string.agents_empty_body),
        )
        return
    }
    // O rascunho privado não pode ir ao estado salvo, que o sistema grava em disco: fica no processo.
    val draftState = if (session.isPrivate) {
        remember(sessionId) { mutableStateOf(store.privateDraft(sessionId)) }
    } else {
        rememberSaveable(sessionId) { mutableStateOf("") }
    }
    var draft by draftState
    val restored by useCases.restored.collectAsStateWithLifecycle()
    val ready by remember(useCases) { useCases.readyAccounts() }.collectAsStateWithLifecycle(initialValue = emptyList())
    val account = ready.firstOrNull { it.ref == session.account }
    val refusedForModel = session.messages.lastOrNull()?.state == MessageState.Failed(AgentFailure.ModelUnavailable)
    val retired = rememberModelRetired(useCases, session, connected = account != null, recheck = refusedForModel)
    if (session.isPrivate) {
        LaunchedEffect(draft) { store.keepPrivateDraft(sessionId, draft) }
    }
    var loadFailed by remember(sessionId) { mutableStateOf(false) }
    LaunchedEffect(sessionId, session.loaded) { loadFailed = !store.load(sessionId) }
    var notice by remember { mutableIntStateOf(0) }
    var preparing by remember(sessionId) { mutableStateOf(false) }
    var pendingAttachSessionId by rememberSaveable(sessionId) { mutableStateOf<String?>(null) }
    var pendingAttachRevision by rememberSaveable(sessionId) { mutableStateOf(-1L) }
    var pendingPreview by remember(sessionId) { mutableStateOf<PreparedChatSend?>(null) }
    var confirming by remember { mutableStateOf<Job?>(null) }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val feedback by store.attachmentFeedback.collectAsStateWithLifecycle()
    val importer = remember(context) { (context.applicationContext as PromptLensApp).graph.attachmentImporter }
    LaunchedEffect(feedback) {
        val item = feedback ?: return@LaunchedEffect
        if (item.sessionId == sessionId) {
            notice = attachmentFeedbackMessage(item.reason)
        }
        store.clearAttachmentFeedback()
    }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        val targetId = pendingAttachSessionId
        val targetRev = pendingAttachRevision
        pendingAttachSessionId = null
        pendingAttachRevision = -1L
        if (uri == null || targetId == null || targetRev < 0L) return@rememberLauncherForActivityResult
        notice = 0
        importer.importFromUri(targetId, targetRev, uri.toString())
    }
    LaunchedEffect(session.draftRevision, draft, session.account, session.modelId) {
        val current = pendingPreview ?: return@LaunchedEffect
        if (current.draftRevision != session.draftRevision ||
            current.rawText != draft.trim() ||
            current.account != session.account ||
            current.modelId != session.modelId
        ) {
            pendingPreview = null
        }
    }
    val listState = rememberLazyListState()
    val lastIndex = session.messages.lastIndex
    LaunchedEffect(session.messages.size, session.revision) {
        if (lastIndex >= 0) listState.animateScrollToItem(lastIndex)
    }
    val busy = session.activeRequestId != null

    fun submit() {
        if (preparing || !session.loaded) return
        // O aviso e a troca já estão na tela; nada sai para um modelo que o provedor retirou.
        if (retired) return
        if (session.draftAttachments.isEmpty()) {
            when (store.send(sessionId, draft)) {
                is SendOutcome.Started -> {
                    draft = ""
                    notice = 0
                }
                SendOutcome.EmptyText -> notice = R.string.conversa_empty_send
                SendOutcome.TooLarge -> notice = R.string.conversa_too_large
                SendOutcome.AccountUnavailable -> notice = R.string.conversa_account_unavailable
                SendOutcome.ModelRetired -> notice = R.string.contas_model_removed
                SendOutcome.RedactionFailed -> notice = R.string.send_dialog_redaction
                SendOutcome.AttachNotSupported -> notice = R.string.conversa_attach_unsupported
                SendOutcome.Busy, SendOutcome.SessionMissing, SendOutcome.NothingToResend, SendOutcome.PreviewInvalidated, SendOutcome.AttachmentsNeedReattach, SendOutcome.LocalOnly,
                SendOutcome.SourceBlocked, SendOutcome.SourceUnconfirmed -> Unit
                SendOutcome.SkillUnavailable -> notice = R.string.skill_unavailable
                SendOutcome.SkillVersionChanged -> notice = R.string.skill_version_changed
                SendOutcome.ReviewPending -> notice = R.string.skill_review_pending
                SendOutcome.OriginsChanged -> notice = R.string.origins_changed_review
            }
            return
        }
        preparing = true
        scope.launch {
            try {
                when (val prepared = store.prepareSend(sessionId, draft)) {
                    is PrepareOutcome.Ready -> {
                        pendingPreview = prepared.prepared
                        notice = 0
                    }
                    PrepareOutcome.EmptyText -> notice = R.string.conversa_empty_send
                    PrepareOutcome.TooLarge -> notice = R.string.conversa_too_large
                    PrepareOutcome.AccountUnavailable -> notice = R.string.conversa_account_unavailable
                    PrepareOutcome.ModelRetired -> notice = R.string.contas_model_removed
                    PrepareOutcome.RedactionFailed -> notice = R.string.send_dialog_redaction
                    PrepareOutcome.Stale -> notice = R.string.conversa_preview_stale
                    PrepareOutcome.AttachNotSupported -> notice = R.string.conversa_attach_unsupported
                    PrepareOutcome.SourceBlocked -> notice = R.string.source_send_blocked
                    PrepareOutcome.SourceUnconfirmed -> notice = R.string.source_send_unconfirmed
                    PrepareOutcome.Busy, PrepareOutcome.SessionMissing -> Unit
                }
            } finally {
                preparing = false
            }
        }
    }

    var showAutonomy by rememberSaveable(sessionId) { mutableStateOf(false) }
    var showSwitch by rememberSaveable(sessionId) { mutableStateOf(false) }
    var showSkills by rememberSaveable(sessionId) { mutableStateOf(false) }
    var showSectionEditor by if (session.isPrivate) {
        remember(sessionId) { mutableStateOf(false) }
    } else {
        rememberSaveable(sessionId) { mutableStateOf(false) }
    }
    var skillView by rememberSaveable(sessionId) { mutableStateOf(SkillView.Interview) }
    val skillHost = LocalSkillHost.current
    val canCustomizeSection = skillHost != null && skillHost.skills.canCustomizeSection(session) && !retired
    val sectionEditorOpen = showSectionEditor && canCustomizeSection
    val interviewOpen = skillHost != null && session.loaded && session.interview != null &&
        skillView != SkillView.Messages && !retired

    val swarmHost = LocalSwarmHost.current
    // Só o que muda com a conversa aberta é anunciado; a entrevista tem o próprio aviso.
    var asked by remember(sessionId) { mutableStateOf(false) }
    LaunchedEffect(busy) { if (busy) asked = true }
    val progress = when {
        interviewOpen || !asked -> null
        busy -> stringResource(R.string.conversa_state_streaming)
        session.messages.lastOrNull()?.state == MessageState.Completed -> stringResource(R.string.conversa_state_completed)
        else -> null
    }
    val cramped = keyboardFillsWindow()
    Column(modifier = Modifier.fillMaxSize().announces(progress)) {
        if (!cramped) ConversationHeader(
            session = session,
            onSwarm = swarmHost?.takeIf { session.loaded }?.let { host -> { host.openFromConversation(session) } },
            onFavorite = { store.setFavorite(sessionId, !session.favorite) },
            onDelete = {
                onClosed()
                store.deleteSession(sessionId)
            },
        )
        // Na entrevista a pergunta e a ação principal têm prioridade; conta e autonomia ficam na conversa.
        if ((!interviewOpen && !cramped) || showAutonomy || showSwitch) Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
            modifier = Modifier.fillMaxWidth().padding(bottom = 6.dp),
        ) {
            Box(
                contentAlignment = Alignment.CenterStart,
                modifier = Modifier
                    .weight(1f)
                    .heightIn(min = 48.dp)
                    .clickable(
                        enabled = !busy && session.loaded,
                        role = Role.Button,
                        onClickLabel = stringResource(R.string.switch_open),
                    ) {
                        showSwitch = !showSwitch
                        showAutonomy = false
                    }
                    .padding(end = 8.dp),
            ) {
                Text(
                    text = stringResource(R.string.conversa_model_chip, session.accountName, session.modelName),
                    style = LensTheme.type.caption,
                    color = LensTheme.colors.accent,
                    fontWeight = FontWeight.SemiBold,
                )
            }
            AutonomyChip(
                mode = session.autonomy,
                onClick = {
                    showAutonomy = !showAutonomy
                    showSwitch = false
                },
            )
        }
        val activePreview = pendingPreview.takeUnless { retired }
        if (showAutonomy) {
            // Ocupa o espaço da conversa: o conteúdo rola e "Usar nesta sessão" fica fixo na base.
            AutonomyPanel(
                session = session,
                onUseInSession = { mode ->
                    useCases.setSessionAutonomy(sessionId, mode)
                    showAutonomy = false
                },
                onUseAsDefault = { mode -> useCases.saveAutonomyDefault(sessionId, mode) },
                modifier = Modifier.weight(1f),
            )
        } else if (showSwitch) {
            SwitchTargetPanel(
                useCases = useCases,
                session = session,
                onDone = { showSwitch = false },
                modifier = Modifier.weight(1f),
            )
        } else if (activePreview != null) {
            AttachmentSendPreviewPanel(
                prepared = activePreview,
                onConfirm = {
                    if (confirming?.isActive != true) {
                        confirming = scope.launch {
                            val outcome = store.confirmPreparedSend(activePreview)
                            pendingPreview = null
                            if (outcome is SendOutcome.Started) draft = ""
                            notice = if (outcome is SendOutcome.Started) 0 else sendFailureNotice(outcome)
                        }
                    }
                },
                onCancel = {
                    confirming?.cancel()
                    pendingPreview = null
                },
                modifier = Modifier.weight(1f),
            )
        } else if (sectionEditorOpen && skillHost != null) {
            SkillSectionCustomizationPanel(
                session = session,
                host = skillHost,
                onClose = { showSectionEditor = false },
                modifier = Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(bottom = 8.dp),
            )
        } else if (showSkills && skillHost != null && !retired) {
            SkillPicker(
                session = session,
                host = skillHost,
                draft = draft,
                onDone = { usedDraft ->
                    if (usedDraft) draft = ""
                    skillView = SkillView.Interview
                    showSkills = false
                },
                modifier = Modifier.weight(1f).verticalScroll(rememberScrollState()),
            )
        } else if (interviewOpen && skillHost != null) {
            if (session.isPrivate) LensCaption(stringResource(R.string.conversa_private_note))
            historyNotice(status)?.takeIf { !session.isPrivate }?.let {
                LensNote(text = stringResource(it), borderColor = LensTheme.colors.approval)
            }
            InterviewPanel(
                session = session,
                store = store,
                host = skillHost,
                view = skillView,
                onView = { skillView = it },
                onCustomizeSection = if (canCustomizeSection) ({ showSectionEditor = true }) else null,
                modifier = Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(bottom = 8.dp),
            )
        } else {
            if (skillHost != null) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    ActiveSkillBar(
                        session = session,
                        host = skillHost,
                        onCustomizeSection = if (canCustomizeSection) ({ showSectionEditor = true }) else null,
                    ) { skillView = SkillView.Interview }
                }
                if (canCustomizeSection) SectionConflictBanner(session, skillHost)
            }
            val omittedHistory = remember(session.messages, session.revision) {
                store.omittedHistoryCount(session)
            }
            if (session.isPrivate) LensCaption(stringResource(R.string.conversa_private_note))
            historyNotice(status)?.takeIf { !session.isPrivate }?.let {
                LensNote(text = stringResource(it), borderColor = LensTheme.colors.approval)
            }
            if (loadFailed) {
                LensNote(text = stringResource(R.string.history_load_failed), borderColor = LensTheme.colors.error)
            } else if (!session.loaded) {
                LensProgress(fraction = null)
            }
            if (omittedHistory > 0) {
                LensCaption(stringResource(R.string.conversa_history_omitted, omittedHistory))
            }
            LazyColumn(
                state = listState,
                modifier = Modifier.weight(1f).fillMaxWidth().padding(vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                itemsIndexed(session.messages, key = { _, message -> message.id }) { index, message ->
                    if (needsTimeHeader(session.messages.getOrNull(index - 1), message)) {
                        TimeHeader(message.createdAt)
                        Spacer(Modifier.height(10.dp))
                    }
                    val canRetry = !busy && !retired &&
                        message.id == session.messages.lastOrNull()?.id &&
                        message.state.canResend()
                    MessageBubble(
                        message = message,
                        request = session.messages.getOrNull(index - 1),
                        structured = session.interview != null,
                        onRetry = if (canRetry) {
                            {
                                val outcome = store.resend(sessionId)
                                if (outcome !is SendOutcome.Started) {
                                    notice = sendFailureNotice(outcome)
                                }
                            }
                        } else {
                            null
                        },
                    )
                }
            }
        }
        session.approval?.let { pending ->
            ApprovalCard(
                view = pending,
                onApprove = { store.approveEffect(sessionId, pending.id, pending.fingerprint) },
                onReject = { store.rejectEffect(sessionId, pending.id) },
            )
            Spacer(Modifier.height(8.dp))
        }
        session.operations.forEach { operation ->
            OperationCard(view = operation, onCancel = { store.cancelEffect(sessionId, operation.id) })
            Spacer(Modifier.height(8.dp))
        }
        if (notice != 0) {
            LensNote(text = stringResource(notice), borderColor = LensTheme.colors.error)
            Spacer(Modifier.height(8.dp))
        }
        if (restored && account == null) {
            LensNote(text = stringResource(R.string.conversa_account_unavailable))
            Spacer(Modifier.height(8.dp))
            LensSecondaryButton(text = stringResource(R.string.contas_title), onClick = onOpenAccounts)
            Spacer(Modifier.height(8.dp))
        }
        // A recusa já traz o mesmo aviso na última mensagem.
        if (retired && !refusedForModel && !showSwitch) {
            LensNote(text = stringResource(R.string.contas_model_removed), borderColor = LensTheme.colors.approval)
            Spacer(Modifier.height(8.dp))
        }
        if (!showSwitch && ((restored && account == null) || retired || refusedForModel)) {
            LensSecondaryButton(
                text = stringResource(R.string.switch_open),
                enabled = session.loaded,
                onClick = {
                    showSwitch = true
                    showAutonomy = false
                },
            )
            Spacer(Modifier.height(8.dp))
        }
        // Com a escolha de autonomia ou prévia abertas o campo some da tela, mas o rascunho fica guardado.
        if (!showAutonomy && !showSwitch && !sectionEditorOpen && (!showSkills || retired) && !interviewOpen && activePreview == null) {
            val attachSupported = account == null || Capability.AttachText in account.capabilities
            AgentComposer(
                value = draft,
                onValueChange = { draft = it },
                busy = busy,
                preparing = preparing,
                loading = !session.loaded,
                onSend = ::submit,
                onCancel = { store.cancel(sessionId) },
                attachments = session.draftAttachments,
                onAttach = {
                    pendingAttachSessionId = session.id
                    pendingAttachRevision = session.draftRevision
                    try {
                        picker.launch(CONVERSA_ATTACHABLE_TYPES)
                    } catch (missing: ActivityNotFoundException) {
                        pendingAttachSessionId = null
                        pendingAttachRevision = -1L
                        notice = R.string.conversa_attach_picker_unavailable
                    }
                },
                attachEnabled = attachSupported,
                attachDisabledReason = if (!attachSupported) stringResource(R.string.conversa_attach_unsupported) else null,
                onRemoveAttachment = { attachmentId -> store.removeDraftAttachment(sessionId, attachmentId) },
                onSkills = if (skillHost != null && !retired) ({ showSkills = true }) else null,
                modifier = Modifier.padding(bottom = 8.dp),
            )
        }
    }
}

/** Confere ao abrir (e a cada troca de conta ou modelo) se o modelo da conversa ainda está na lista do provedor. */
@Composable
internal fun rememberModelRetired(
    useCases: AgentUseCases,
    session: ChatSession?,
    connected: Boolean,
    recheck: Boolean = false,
): Boolean {
    var retired by remember(session?.account, session?.modelId) { mutableStateOf(false) }
    LaunchedEffect(session?.account, session?.modelId, connected, recheck) {
        retired = connected && session != null && useCases.isModelRetired(session.account, session.modelId)
    }
    return retired
}

/**
 * Contas e modelos (tela 26). Agrupadas por provedor. Conectar roda o login pelo navegador do sistema, dono
 * no [LoginCoordinator] (sobrevive a girar a tela). Desconectar pede confirmação e não muda as outras contas.
 * Abaixo, a escolha de conta e modelo de Conversa ou de Melhorar, separada uma da outra.
 */
@Composable
fun ContasContent(
    useCases: AgentUseCases,
    login: LoginCoordinator,
    unavailable: List<UnavailableProvider>,
    onOpenCatalog: (AccountRef) -> Unit = {},
) {
    val scope = rememberCoroutineScope()
    val paused by useCases.pausedAccounts().collectAsStateWithLifecycle(initialValue = emptySet())
    val restored by useCases.restored.collectAsStateWithLifecycle()
    val loginState by login.state.collectAsStateWithLifecycle()
    var pendingDisconnect by remember { mutableStateOf<AgentAccount?>(null) }
    var notice by remember { mutableIntStateOf(0) }
    val loginBusy = loginState is LoginState.Waiting

    if (notice != 0) {
        LensNote(text = stringResource(notice))
        Spacer(Modifier.height(8.dp))
    }
    // Antes da restauração, "desconectada" seria mentira: a conta ainda está sendo lida do cofre.
    if (restored) {
        useCases.adapters.forEach { adapter ->
            ProviderSection(
                adapter = adapter,
                paused = paused,
                loginState = loginState,
                loginBusy = loginBusy,
                onConnect = { reauth -> login.start(adapter, reauth) },
                onCancelLogin = { login.cancel() },
                onTogglePause = { account -> useCases.setPaused(account.ref, paused = account.ref !in paused) },
                onDisconnect = { pendingDisconnect = it },
                onOpenCatalog = onOpenCatalog,
            )
        }
    } else {
        LensCaption(stringResource(R.string.contas_loading))
    }
    unavailable.forEach { provider ->
        LensSectionTitle(text = provider.displayName)
        LensListRow(
            headline = provider.displayName,
            supporting = stringResource(R.string.contas_unavailable_label, provider.reason),
            leading = { LensTile(icon = R.drawable.ic_lock) },
        )
    }
    Spacer(Modifier.height(12.dp))
    FunctionChoiceSection(useCases = useCases)
    Spacer(Modifier.height(10.dp))
    LensCaption(stringResource(R.string.contas_note))
    LensCaption(stringResource(R.string.contas_no_tools))

    pendingDisconnect?.let { account ->
        AlertDialog(
            onDismissRequest = { pendingDisconnect = null },
            title = { Text(stringResource(R.string.contas_disconnect_title, account.displayName)) },
            text = { Text(stringResource(R.string.contas_disconnect_body)) },
            confirmButton = {
                TextButton(onClick = {
                    pendingDisconnect = null
                    scope.launch {
                        // Falha de gravação no cofre não pode derrubar o app: a conta segue conectada e o aviso diz isso.
                        notice = try {
                            val result = useCases.disconnect(account.ref)
                            if (result == DisconnectResult.LocalOnly) R.string.contas_disconnect_local_only else 0
                        } catch (cancelled: kotlinx.coroutines.CancellationException) {
                            throw cancelled
                        } catch (failure: Exception) {
                            R.string.contas_disconnect_failed
                        }
                    }
                }) { Text(stringResource(R.string.contas_confirm_disconnect)) }
            },
            dismissButton = {
                TextButton(onClick = { pendingDisconnect = null }) { Text(stringResource(R.string.action_cancel)) }
            },
        )
    }
}

@Composable
private fun ProviderSection(
    adapter: AgentAdapter,
    paused: Set<AccountRef>,
    loginState: LoginState,
    loginBusy: Boolean,
    onConnect: (AccountRef?) -> Unit,
    onCancelLogin: () -> Unit,
    onTogglePause: (AgentAccount) -> Unit,
    onDisconnect: (AgentAccount) -> Unit,
    onOpenCatalog: (AccountRef) -> Unit,
) {
    // A API da Anthropic conecta por chave, sem navegador nem LoginCoordinator.
    val keyAdapter = adapter as? AnthropicApiAdapter
    var enteringKey by rememberSaveable(adapter.providerId) { mutableStateOf(false) }
    val connect: (AccountRef?) -> Unit = if (keyAdapter != null) ({ enteringKey = true }) else onConnect
    val accounts by adapter.accounts.collectAsStateWithLifecycle()
    val isCodex = adapter.providerId == CodexAdapter.PROVIDER_ID
    val title = if (isCodex) stringResource(R.string.contas_codex_label) else adapter.displayName
    val waiting = loginState is LoginState.Waiting && loginState.providerId == adapter.providerId
    val failed = (loginState as? LoginState.Failed)?.takeIf { it.providerId == adapter.providerId }
    LensSectionTitle(text = title)
    if (isCodex && accounts.isEmpty()) {
        LensCaption(stringResource(R.string.contas_codex_intro))
    }
    if (accounts.isEmpty()) {
        LensListRow(
            headline = title,
            supporting = stringResource(R.string.contas_status_disconnected),
            leading = { LensTile(icon = R.drawable.ic_user) },
            trailing = if (loginBusy || enteringKey) null else ({ SmallAction(stringResource(R.string.contas_connect), subject = title) { connect(null) } }),
        )
    }
    if (keyAdapter != null && enteringKey) {
        ClaudeKeyCard(
            adapter = keyAdapter,
            onConnected = { ref ->
                enteringKey = false
                onOpenCatalog(ref)
            },
            onCancel = { enteringKey = false },
        )
    }
    if (waiting) {
        LensNote(text = stringResource(R.string.contas_login_waiting))
        Row(modifier = Modifier.padding(start = 16.dp, bottom = 8.dp)) {
            SmallAction(stringResource(R.string.contas_login_cancel), onClick = onCancelLogin)
        }
    }
    failed?.let {
        LensNote(text = stringResource(agentFailureMessage(it.failure)), borderColor = LensTheme.colors.error)
    }
    accounts.forEach { account ->
        val isPaused = account.ref in paused
        val status = when {
            isPaused -> stringResource(R.string.contas_status_paused)
            account.status == AccountStatus.ReauthRequired -> stringResource(R.string.contas_status_reauth)
            account.status is AccountStatus.Unavailable -> stringResource(R.string.contas_status_unavailable)
            else -> stringResource(R.string.contas_status_ready)
        }
        val capabilities = account.capabilities.map { stringResource(capabilityLabel(it)) }.joinToString(" · ")
        LensListRow(
            headline = account.displayName,
            supporting = listOfNotNull(
                status,
                account.detail,
                stringResource(R.string.contas_capabilities, capabilities),
            ).joinToString("\n"),
            leading = { LensTile(icon = R.drawable.ic_user) },
            trailing = if (keyAdapter != null) ({ RowArrow() }) else null,
            onClick = if (keyAdapter != null) ({ onOpenCatalog(account.ref) }) else null,
        )
        Row(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.padding(start = 16.dp, bottom = 8.dp),
        ) {
            if (account.status == AccountStatus.ReauthRequired && !loginBusy) {
                SmallAction(stringResource(R.string.contas_connect), subject = account.displayName) { connect(account.ref) }
            }
            SmallAction(
                stringResource(if (isPaused) R.string.contas_resume else R.string.contas_pause),
                subject = account.displayName,
            ) { onTogglePause(account) }
            SmallAction(stringResource(R.string.contas_disconnect), subject = account.displayName) { onDisconnect(account) }
        }
        LensRowDivider()
    }
    if (accounts.isNotEmpty() && !loginBusy && !enteringKey) {
        SmallAction(stringResource(R.string.contas_add_account), subject = title) { connect(null) }
    }
}

/**
 * Retorna a nova escolha ao tocar em uma conta, ou `null` quando a conta já está selecionada
 * (evita apagar o modelo salvo em toques repetidos).
 */
internal fun selectAccountChoice(current: FunctionChoice, tapped: AccountRef): FunctionChoice? =
    if (current.account == tapped) null else FunctionChoice(tapped, modelId = null)

/** Escolha de conta e modelo de uma função. Persiste só IDs; nunca copia o destino para a outra função. */
@Composable
private fun FunctionChoiceSection(useCases: AgentUseCases) {
    var function by rememberSaveable { mutableIntStateOf(0) }
    val improve = function == 1
    val swarm = function == 2
    val title = stringResource(
        when {
            improve -> R.string.contas_function_improve
            swarm -> R.string.shortcut_swarm
            else -> R.string.contas_function_agent
        },
    )
    val ready by useCases.readyAccounts().collectAsStateWithLifecycle(initialValue = emptyList())
    val choiceFlow = when {
        improve -> useCases.improveChoiceFlow()
        swarm -> useCases.swarmChoiceFlow()
        else -> useCases.conversationChoiceFlow()
    }
    val choice by choiceFlow.collectAsStateWithLifecycle()
    var attempt by remember { mutableIntStateOf(0) }
    var models by remember { mutableStateOf<ModelsResult?>(null) }
    LaunchedEffect(choice.account, attempt) {
        models = null
        val ref = choice.account
        models = if (ref == null) null else useCases.modelsOf(ref)
    }
    // Valor, e não função local: o Compose guardava o toque com a aba antiga e gravava na função errada.
    val save: (FunctionChoice) -> Unit = { next ->
        when {
            improve -> useCases.setImproveChoice(next)
            swarm -> useCases.setSwarmChoice(next)
            else -> useCases.setConversationChoice(next)
        }
    }

    LensSegmented(
        options = listOf(
            stringResource(R.string.contas_segment_agent),
            stringResource(R.string.contas_segment_improve),
            stringResource(R.string.shortcut_swarm),
        ),
        selectedIndex = function,
        onSelect = { function = it },
    )
    LensSectionTitle(text = stringResource(R.string.contas_choose_account, title))
    if (ready.isEmpty()) {
        LensCaption(stringResource(R.string.contas_none_connected))
        return
    }
    ready.forEach { account ->
        val selected = account.ref == choice.account
        LensListRow(
            headline = account.displayName,
            supporting = if (selected) stringResource(R.string.contas_status_ready) else null,
            leading = { LensTile(icon = R.drawable.ic_user) },
            trailing = { if (selected) CheckIcon() },
            onClick = { selectAccountChoice(choice, account.ref)?.let(save) },
        )
    }
    val saved = choice.account ?: return
    if (ready.none { it.ref == saved }) {
        LensNote(text = stringResource(R.string.contas_chosen_unavailable))
        return
    }
    LensSectionTitle(text = stringResource(R.string.contas_choose_model, title))
    when (val state = models) {
        null -> {
            LensProgress(fraction = null)
            Spacer(Modifier.height(8.dp))
            LensCaption(stringResource(R.string.contas_models_loading))
        }
        is ModelsResult.Failed -> {
            // Erro de rede não apaga a escolha salva e não é "modelo removido".
            LensNote(text = stringResource(agentFailureMessage(state.failure)), borderColor = LensTheme.colors.error)
            LensSecondaryButton(text = stringResource(R.string.contas_models_retry), onClick = { attempt++ })
        }
        is ModelsResult.Loaded -> {
            val savedModel = choice.modelId
            if (savedModel != null && state.models.none { it.id == savedModel }) {
                LensNote(text = stringResource(R.string.contas_model_removed))
            }
            state.models.forEach { model ->
                val selected = model.id == savedModel
                LensListRow(
                    headline = model.name,
                    supporting = model.id,
                    trailing = { if (selected) CheckIcon() },
                    onClick = { save(FunctionChoice(saved, model.id)) },
                )
            }
        }
    }
}

private val CONVERSA_ATTACHABLE_TYPES = arrayOf("text/*", "application/json", "application/xml")

private fun capabilityLabel(capability: Capability): Int = when (capability) {
    Capability.Login -> R.string.cap_login
    Capability.Improve -> R.string.cap_improve
    Capability.Conversation -> R.string.cap_conversation
    Capability.AttachText -> R.string.cap_attach_text
    Capability.AttachImage -> R.string.cap_attach_image
    Capability.Tools -> R.string.cap_tools
    Capability.Resume -> R.string.cap_resume
    Capability.Cancel -> R.string.cap_cancel
}

/**
 * Confirmação de "Enviar ao agente": destino, projeto e conteúdo mascarado. O destino mostrado é o que
 * recebe o envio: a conversa é criada com a conta e o modelo exibidos, sem resolver de novo. Falha aparece.
 */
@Composable
fun SendToAgentConfirm(
    useCases: AgentUseCases,
    text: String,
    onCancel: () -> Unit,
    onSent: (String) -> Unit,
) {
    var attempt by remember { mutableIntStateOf(0) }
    var notice by remember { mutableIntStateOf(0) }
    val target by produceState<ChatTarget?>(initialValue = null, attempt) {
        value = useCases.targetFor(useCases.conversationChoice())
    }
    val masked = remember(text) { useCases.store.maskedPreview(text) }
    val previewProjectId = remember(attempt) { useCases.activeProjectId() }
    val previewProjectName = remember(attempt) { useCases.activeProjectName() }
    val previewOrigins = remember(previewProjectId, previewProjectName, attempt) {
        useCases.store.previewOriginsFor(previewProjectId, previewProjectName)
    }
    val ready = target as? ChatTarget.Ready
    val destination = when (val t = target) {
        is ChatTarget.Ready -> "${t.accountName} · ${t.model.name}"
        ChatTarget.ModelRemoved -> stringResource(R.string.contas_model_removed)
        ChatTarget.NoAccount -> stringResource(R.string.send_dialog_no_account)
        is ChatTarget.ChosenUnavailable -> stringResource(R.string.contas_chosen_unavailable)
        is ChatTarget.ModelsFailed -> stringResource(agentFailureMessage(t.failure))
        null -> ""
    }
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        LensSectionTitle(text = stringResource(R.string.send_dialog_title))
        LensCard {
            LensCaption(stringResource(R.string.send_dialog_destination))
            Text(text = destination, style = LensTheme.type.action, color = LensTheme.colors.text)
            Spacer(Modifier.height(8.dp))
            LensCaption(stringResource(R.string.send_dialog_project))
            Text(text = previewProjectName ?: stringResource(R.string.send_dialog_project_none), style = LensTheme.type.action, color = LensTheme.colors.text)
        }
        LensCard {
            LensCaption(stringResource(R.string.send_dialog_content))
            Column(modifier = Modifier.heightIn(max = 200.dp).verticalScroll(rememberScrollState())) {
                Text(
                    text = masked ?: stringResource(R.string.send_dialog_redaction),
                    style = LensTheme.type.body,
                    color = LensTheme.colors.text,
                )
            }
        }
        InstructionOriginsSection(origins = previewOrigins)
        LensCaption(stringResource(R.string.send_dialog_hint))
        if (masked == null) {
            LensNote(text = stringResource(R.string.send_dialog_redaction))
        }
        if (target is ChatTarget.ModelsFailed) {
            LensSecondaryButton(text = stringResource(R.string.contas_models_retry), onClick = { attempt++ })
        }
        if (notice != 0) {
            LensNote(text = stringResource(notice), borderColor = LensTheme.colors.error)
        }
        LensPrimaryButton(
            text = stringResource(R.string.send_dialog_confirm),
            icon = R.drawable.ic_send,
            enabled = ready != null && masked != null,
            onClick = {
                val chosen = ready ?: return@LensPrimaryButton
                val currentProjectId = useCases.activeProjectId()
                val currentProjectName = useCases.activeProjectName()
                val currentOrigins = useCases.store.previewOriginsFor(currentProjectId, currentProjectName)
                if (currentProjectId != previewProjectId || currentOrigins != previewOrigins) {
                    notice = R.string.origins_changed_review
                    attempt++
                    return@LensPrimaryButton
                }
                val id = useCases.createIn(chosen)
                if (id == null) {
                    notice = R.string.contas_new_conversation_failed
                    return@LensPrimaryButton
                }
                when (val outcome = useCases.store.send(id, text, expectedOrigins = previewOrigins)) {
                    is SendOutcome.Started -> onSent(id)
                    else -> {
                        useCases.store.deleteSession(id)
                        notice = sendFailureNotice(outcome)
                    }
                }
            },
        )
        LensSecondaryButton(text = stringResource(R.string.action_cancel), onClick = onCancel)
    }
}

@Composable
private fun SmallAction(label: String, subject: String? = null, onClick: () -> Unit) {
    Box(
        modifier = Modifier
            .heightIn(min = 48.dp)
            .clickable(role = Role.Button, onClick = onClick)
            // Há um botão igual por provedor e por conta: o leitor de tela precisa dizer de qual é.
            .semantics { if (subject != null) contentDescription = "$label: $subject" }
            .padding(horizontal = 8.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(text = label, style = LensTheme.type.caption, color = LensTheme.colors.accent, fontWeight = FontWeight.SemiBold)
    }
}

/** Ícone de fim de linha. */
internal val SmallIcon = Modifier.height(16.dp).width(16.dp)

@Composable
internal fun ChevronIcon() {
    Icon(
        painter = painterResource(R.drawable.ic_arrow_right),
        contentDescription = null,
        tint = LensTheme.colors.textSecondary,
        modifier = Modifier.height(16.dp),
    )
}

@Composable
internal fun CheckIcon() {
    Icon(
        painter = painterResource(R.drawable.ic_check),
        contentDescription = stringResource(R.string.contas_selected),
        tint = LensTheme.colors.success,
        modifier = Modifier.height(18.dp).width(18.dp),
    )
}
