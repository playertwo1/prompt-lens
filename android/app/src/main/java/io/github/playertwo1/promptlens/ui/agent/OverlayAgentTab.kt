package io.github.playertwo1.promptlens.ui.agent

import io.github.playertwo1.promptlens.ui.skills.SkillView
import io.github.playertwo1.promptlens.ui.skills.SkillPicker
import io.github.playertwo1.promptlens.ui.skills.LocalSkillHost
import io.github.playertwo1.promptlens.ui.skills.InterviewPanel
import io.github.playertwo1.promptlens.ui.skills.ActiveSkillBar
import io.github.playertwo1.promptlens.ui.skills.SectionConflictBanner
import io.github.playertwo1.promptlens.ui.skills.SkillSectionCustomizationPanel
import android.content.ActivityNotFoundException
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AgentUseCases
import io.github.playertwo1.promptlens.agent.canResend
import io.github.playertwo1.promptlens.agent.PrepareOutcome
import io.github.playertwo1.promptlens.agent.PreparedChatSend
import io.github.playertwo1.promptlens.agent.SendOutcome
import io.github.playertwo1.promptlens.overlay.OverlayDocumentPickerActivity
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensIconButton
import io.github.playertwo1.promptlens.ui.components.LensNote
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** Quantas mensagens recentes o balão mostra. A conversa completa abre em "Expandir". */
private const val OVERLAY_MESSAGES = 4

/** Altura da aba Agente que sobra para a área de escolha, depois do chip e do botão fixo "Usar nesta sessão". */
private val OVERLAY_AUTONOMY_CHROME = 150.dp
private val OVERLAY_AUTONOMY_MIN_SCROLL = 120.dp

/**
 * Aba Agente do balão. Usa a mesma sessão da tela de conversas: o que se envia aqui aparece lá e vice-versa.
 * Sem conta pronta, mostra o motivo e não cria conversa. Fechar e reabrir o painel não perde mensagens nem
 * a transmissão em andamento: o estado vive no SessionStore do processo.
 */
@Composable
fun OverlayAgentTab(
    useCases: AgentUseCases,
    onOpenAccounts: () -> Unit,
    /** Altura útil do corpo do balão. Com a escolha de autonomia aberta, o botão fica fixo nesta altura. */
    maxHeight: Dp,
) {
    val store = useCases.store
    val sessions by store.sessions.collectAsStateWithLifecycle()
    val currentId by store.currentSessionId.collectAsStateWithLifecycle()
    val ready by useCases.readyAccounts().collectAsStateWithLifecycle(initialValue = emptyList())
    val session = sessions.firstOrNull { it.id == currentId }
    val historyStatus by store.historyStatus.collectAsStateWithLifecycle()
    val feedback by store.attachmentFeedback.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val draft by store.overlayDraft.collectAsStateWithLifecycle()
    var notice by remember { mutableIntStateOf(0) }
    var preparing by remember(currentId) { mutableStateOf(false) }
    // Chave pelo id da sessão: trocar de conversa fecha a escolha em vez de mostrar a outra conversa com ela aberta.
    var showAutonomy by rememberSaveable(currentId) { mutableStateOf(false) }
    // Guarda para qual conversa a escolha foi aberta: ela pode acabar de ser criada.
    var skillsFor by rememberSaveable { mutableStateOf<String?>(null) }
    val retired = rememberModelRetired(useCases, session, connected = ready.any { it.ref == session?.account })
    val showSkills = session != null && skillsFor == session.id && !retired
    var skillView by rememberSaveable(currentId) { mutableStateOf(SkillView.Interview) }
    val skillHost = LocalSkillHost.current
    val canCustomizeSection = session != null && skillHost != null && skillHost.skills.canCustomizeSection(session) && !retired
    var showSectionEditor by if (session?.isPrivate == true) {
        remember(currentId) { mutableStateOf(false) }
    } else {
        rememberSaveable(currentId) { mutableStateOf(false) }
    }
    val sectionEditorOpen = showSectionEditor && canCustomizeSection
    val interviewOpen = skillHost != null && session?.loaded == true && session.interview != null &&
        skillView != SkillView.Messages && !retired
    var loadFailed by remember(currentId) { mutableStateOf(false) }
    LaunchedEffect(currentId, session?.loaded) {
        loadFailed = session != null && !store.load(session.id)
    }
    var pendingPreview by remember(currentId) { mutableStateOf<PreparedChatSend?>(null) }
    var confirming by remember { mutableStateOf<Job?>(null) }

    LaunchedEffect(feedback) {
        val item = feedback ?: return@LaunchedEffect
        if (item.sessionId == currentId || sessions.none { it.id == item.sessionId }) {
            notice = attachmentFeedbackMessage(item.reason)
        }
        store.clearAttachmentFeedback()
    }
    LaunchedEffect(session?.draftRevision, draft, session?.account, session?.modelId) {
        val current = pendingPreview ?: return@LaunchedEffect
        if (session == null ||
            current.draftRevision != session.draftRevision ||
            current.rawText != draft.trim() ||
            current.account != session.account ||
            current.modelId != session.modelId
        ) {
            pendingPreview = null
        }
    }

    val activePreview = pendingPreview.takeUnless { retired }
    val scrollMax = (maxHeight - OVERLAY_AUTONOMY_CHROME).coerceAtLeast(OVERLAY_AUTONOMY_MIN_SCROLL)
    if (session == null) {
        LensCaption(
            stringResource(
                if (ready.isEmpty()) R.string.overlay_agent_no_account else R.string.overlay_agent_no_session,
            ),
        )
    } else {
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
            LensCaption(
                text = session.title.ifEmpty { stringResource(R.string.agents_untitled) },
                modifier = Modifier.weight(1f).padding(end = 8.dp),
            )
            if (session.messages.isNotEmpty() || !session.loaded) {
                LensIconButton(
                    painter = painterResource(R.drawable.ic_plus),
                    contentDescription = stringResource(R.string.agents_new_conversation),
                    onClick = {
                        if (ready.isEmpty()) {
                            onOpenAccounts()
                        } else {
                            scope.launch {
                                notice = if (useCases.newConversation() == null) R.string.contas_new_conversation_failed else 0
                            }
                        }
                    },
                )
            }
            AutonomyChip(mode = session.autonomy, onClick = { showAutonomy = !showAutonomy })
        }
        if (session.isPrivate) LensCaption(stringResource(R.string.conversa_private_note))
        historyNotice(historyStatus)?.takeIf { !session.isPrivate }?.let { LensNote(text = stringResource(it)) }
        if (showAutonomy) {
            // A escolha acontece dentro do painel: nada de Dialog nem folha que dependa de uma Activity.
            AutonomyPanel(
                session = session,
                onUseInSession = { mode ->
                    useCases.setSessionAutonomy(session.id, mode)
                    showAutonomy = false
                },
                onUseAsDefault = { mode -> useCases.saveAutonomyDefault(session.id, mode) },
                compact = true,
                scrollMaxHeight = scrollMax,
            )
        } else if (activePreview != null) {
            AttachmentSendPreviewPanel(
                prepared = activePreview,
                onConfirm = {
                    if (confirming?.isActive != true) {
                        confirming = scope.launch {
                            val outcome = store.confirmPreparedSend(activePreview)
                            pendingPreview = null
                            if (outcome is SendOutcome.Started) store.updateOverlayDraft("")
                            notice = if (outcome is SendOutcome.Started) 0 else sendFailureNotice(outcome)
                        }
                    }
                },
                onCancel = {
                    confirming?.cancel()
                    pendingPreview = null
                },
                compact = true,
                scrollMaxHeight = scrollMax,
            )
        } else if (sectionEditorOpen && skillHost != null) {
            SkillSectionCustomizationPanel(
                session = session,
                host = skillHost,
                onClose = { showSectionEditor = false },
            )
        } else if (showSkills && skillHost != null) {
            SkillPicker(
                session = session,
                host = skillHost,
                draft = draft,
                onDone = { usedDraft ->
                    if (usedDraft) store.updateOverlayDraft("")
                    skillView = SkillView.Interview
                    skillsFor = null
                },
            )
        } else if (interviewOpen && skillHost != null) {
            InterviewPanel(
                session = session,
                store = store,
                host = skillHost,
                view = skillView,
                onView = { skillView = it },
                onCustomizeSection = if (canCustomizeSection) ({ showSectionEditor = true }) else null,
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
            if (omittedHistory > 0) {
                LensCaption(stringResource(R.string.conversa_history_omitted, omittedHistory))
            }
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                if (loadFailed) {
                    LensNote(text = stringResource(R.string.history_load_failed))
                } else if (!session.loaded) {
                    LensCaption(stringResource(R.string.history_loading))
                }
                session.messages.withIndex().toList().takeLast(OVERLAY_MESSAGES).forEach { (index, message) ->
                    val canRetry = session.activeRequestId == null && !retired &&
                        message.id == session.messages.lastOrNull()?.id &&
                        message.state.canResend()
                    MessageBubble(
                        message = message,
                        request = session.messages.getOrNull(index - 1),
                        structured = session.interview != null,
                        onRetry = if (canRetry) {
                            {
                                val outcome = store.resend(session.id)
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
                onApprove = { store.approveEffect(session.id, pending.id, pending.fingerprint) },
                onReject = { store.rejectEffect(session.id, pending.id) },
            )
        }
        session.operations.forEach { operation ->
            OperationCard(view = operation, onCancel = { store.cancelEffect(session.id, operation.id) })
        }
    }
    if (retired) LensNote(text = stringResource(R.string.contas_model_removed))
    if (notice != 0) LensNote(text = stringResource(notice))

    fun launchPickerFor(targetSessionId: String, draftRevision: Long, deleteIfEmptyOnCancel: Boolean) {
        try {
            context.startActivity(
                OverlayDocumentPickerActivity.intent(
                    context = context,
                    sessionId = targetSessionId,
                    draftRevision = draftRevision,
                    deleteIfEmptyOnCancel = deleteIfEmptyOnCancel,
                ),
            )
        } catch (missing: ActivityNotFoundException) {
            if (deleteIfEmptyOnCancel) store.deleteSessionIfEmpty(targetSessionId)
            notice = R.string.conversa_attach_picker_unavailable
        }
    }

    fun attach() {
        val current = session
        if (current != null) {
            launchPickerFor(current.id, current.draftRevision, deleteIfEmptyOnCancel = false)
            return
        }
        if (ready.isEmpty()) {
            onOpenAccounts()
            return
        }
        scope.launch {
            val created = useCases.newConversation()
            if (created == null) {
                notice = R.string.contas_new_conversation_failed
                return@launch
            }
            val rev = store.sessions.value.firstOrNull { it.id == created }?.draftRevision ?: 0L
            launchPickerFor(created, rev, deleteIfEmptyOnCancel = true)
        }
    }

    fun openSkills() {
        if (session != null) {
            skillsFor = session.id
        } else if (ready.isEmpty()) {
            onOpenAccounts()
        } else {
            scope.launch {
                val created = useCases.newConversation()
                notice = if (created == null) R.string.contas_new_conversation_failed else 0
                skillsFor = created
            }
        }
    }

    fun submit() {
        if (preparing || retired) return
        val target = session
        if (target != null) {
            if (target.draftAttachments.isNotEmpty()) {
                preparing = true
                scope.launch {
                    try {
                        when (val prepared = store.prepareSend(target.id, draft)) {
                            is PrepareOutcome.Ready -> {
                                pendingPreview = prepared.prepared
                                notice = 0
                            }
                            PrepareOutcome.RedactionFailed -> notice = R.string.send_dialog_redaction
                            PrepareOutcome.AccountUnavailable -> notice = R.string.conversa_account_unavailable
                            PrepareOutcome.ModelRetired -> notice = R.string.contas_model_removed
                            PrepareOutcome.EmptyText -> notice = R.string.conversa_empty_send
                            PrepareOutcome.TooLarge -> notice = R.string.conversa_too_large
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
                return
            }
            when (store.send(target.id, draft)) {
                is SendOutcome.Started -> {
                    store.updateOverlayDraft("")
                    notice = 0
                }
                SendOutcome.AccountUnavailable -> notice = R.string.conversa_account_unavailable
                SendOutcome.RedactionFailed -> notice = R.string.send_dialog_redaction
                SendOutcome.EmptyText -> notice = R.string.conversa_empty_send
                SendOutcome.TooLarge -> notice = R.string.conversa_too_large
                SendOutcome.AttachNotSupported -> notice = R.string.conversa_attach_unsupported
                SendOutcome.OriginsChanged -> notice = R.string.origins_changed_review
                else -> Unit
            }
            return
        }
        if (ready.isEmpty()) {
            onOpenAccounts()
            return
        }
        scope.launch {
            val created = useCases.newConversation()
            if (created == null) {
                notice = R.string.contas_new_conversation_failed
                return@launch
            }
            when (val outcome = store.send(created, draft)) {
                is SendOutcome.Started -> store.updateOverlayDraft("")
                else -> {
                    store.deleteSession(created)
                    notice = sendFailureNotice(outcome)
                }
            }
        }
    }

    if (!showAutonomy && !sectionEditorOpen && !showSkills && !interviewOpen && activePreview == null) {
        val attachSupported = session?.let { store.canAttachText(it.account) } ?: true
        AgentComposer(
            value = draft,
            onValueChange = { store.updateOverlayDraft(it) },
            busy = session?.activeRequestId != null,
            preparing = preparing,
            loading = session?.loaded == false,
            onSend = ::submit,
            onCancel = { session?.let { store.cancel(it.id) } },
            attachments = session?.draftAttachments.orEmpty(),
            onAttach = ::attach,
            attachEnabled = attachSupported,
            attachDisabledReason = if (!attachSupported) stringResource(R.string.conversa_attach_unsupported) else null,
            onRemoveAttachment = { attachmentId -> session?.let { store.removeDraftAttachment(it.id, attachmentId) } },
            onSkills = if (skillHost != null && !retired) ::openSkills else null,
            modifier = Modifier,
        )
    }
}
