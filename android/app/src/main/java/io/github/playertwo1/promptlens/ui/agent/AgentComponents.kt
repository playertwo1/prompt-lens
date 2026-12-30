package io.github.playertwo1.promptlens.ui.agent

import android.content.ClipboardManager
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.ChatMessage
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.agent.PrepareOutcome
import io.github.playertwo1.promptlens.agent.PreparedChatSend
import io.github.playertwo1.promptlens.agent.SendOutcome
import io.github.playertwo1.promptlens.agent.SessionStore.AttachmentFeedbackReason
import io.github.playertwo1.promptlens.agent.canResend
import io.github.playertwo1.promptlens.agent.formatAttachmentBytes
import io.github.playertwo1.promptlens.agent.toFailureReason
import io.github.playertwo1.promptlens.editor.Attachment
import io.github.playertwo1.promptlens.skills.SkillProtocol
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensChip
import io.github.playertwo1.promptlens.ui.components.LensIconButton
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensMarkdown
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.components.LensWorkingIris
import io.github.playertwo1.promptlens.ui.editor.clipFor
import io.github.playertwo1.promptlens.ui.keyboardFillsWindow
import io.github.playertwo1.promptlens.ui.screens.failureMessage
import io.github.playertwo1.promptlens.ui.skills.InstructionOriginsSection
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.delay

/**
 * Bolha de uma mensagem. O estado aparece como texto, não só como cor. Resposta Incerta mostra "Reenviar"
 * como ação explícita. Copiar só acontece quando o usuário toca.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun MessageBubble(
    message: ChatMessage,
    onRetry: (() -> Unit)?,
    modifier: Modifier = Modifier,
    /** Pedido que gerou esta resposta, para revisar antes de repetir uma interrompida. */
    request: ChatMessage? = null,
    /** Resposta de uma entrevista: mostra a pergunta por extenso, nunca o JSON. */
    structured: Boolean = false,
) {
    val colors = LensTheme.colors
    val context = LocalContext.current
    val copyLabel = stringResource(R.string.clip_result_label)
    if (message.role == AgentRole.User) {
        Column(modifier = modifier.fillMaxWidth(), horizontalAlignment = Alignment.End) {
            Column(
                modifier = Modifier
                    .fillMaxWidth(0.86f)
                    .background(colors.accent.copy(alpha = 0.14f), RoundedCornerShape(18.dp, 18.dp, 4.dp, 18.dp))
                    .padding(horizontal = 14.dp, vertical = 10.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                if (message.text.isNotEmpty()) {
                    Text(text = message.text, style = LensTheme.type.body, color = colors.text)
                }
                if (message.attachments.isNotEmpty()) {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        message.attachments.forEach { attachment ->
                            LensChip(
                                label = stringResource(
                                    R.string.conversa_attachment_chip,
                                    attachment.name,
                                    formatAttachmentBytes(attachment.bytes),
                                ),
                            )
                        }
                    }
                }
                if (message.state == MessageState.Sending) {
                    LensCaption(stringResource(R.string.conversa_state_sending))
                }
            }
        }
        return
    }
    val answer = remember(message.text, structured) {
        when {
            !structured -> message.text
            else -> SkillProtocol.readable(message.text)
                ?: message.text.takeUnless { it.trimStart().startsWith("{") || it.trimStart().startsWith("```") }.orEmpty()
        }
    }
    Column(modifier = modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        if (answer.isNotEmpty()) {
            LensMarkdown(answer)
        }
        when (val state = message.state) {
            MessageState.Sending -> LensCaption(stringResource(R.string.conversa_state_sending))
            MessageState.Streaming -> Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                // O texto ao lado já diz o estado.
                Box(Modifier.clearAndSetSemantics {}) { LensWorkingIris(description = "", size = 28.dp) }
                LensCaption(stringResource(R.string.conversa_state_streaming))
            }
            MessageState.Cancelling -> LensCaption(stringResource(R.string.conversa_cancelling))
            MessageState.Completed -> if (answer.isNotEmpty()) {
                var copied by remember(message.id, answer) { mutableStateOf(false) }
                LaunchedEffect(copied) {
                    if (copied) {
                        delay(COPY_CONFIRM_MS)
                        copied = false
                    }
                }
                TextButton(
                    onClick = {
                        val clipboard = context.getSystemService(ClipboardManager::class.java)
                        if (clipboard != null) {
                            clipboard.setPrimaryClip(clipFor(copyLabel, answer, sensitive = false))
                            copied = true
                        }
                    },
                    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                ) {
                    Text(
                        text = stringResource(if (copied) R.string.action_copied else R.string.conversa_copy),
                        style = LensTheme.type.caption,
                        color = colors.accent,
                    )
                }
            }
            is MessageState.Failed -> {
                LensNote(text = stringResource(agentFailureMessage(state.failure)), borderColor = colors.error)
                (state.failure as? AgentFailure.UsageLimit)?.url?.let { UsageLinkButton(it) }
                if (onRetry != null) {
                    LensSecondaryButton(
                        text = stringResource(R.string.conversa_retry_failed),
                        onClick = onRetry,
                        icon = R.drawable.ic_send,
                    )
                }
            }
            is MessageState.Cancelled -> LensCaption(
                stringResource(
                    if (state.byAccountDisconnect) R.string.conversa_state_cancelled_disconnect else R.string.conversa_state_cancelled,
                ),
            )
            MessageState.Interrupted -> {
                LensNote(text = stringResource(R.string.conversa_interrupted))
                if (onRetry != null && request != null) ReviewRequest(request, onRetry)
            }
            MessageState.Uncertain -> {
                LensNote(text = stringResource(R.string.conversa_uncertain), borderColor = colors.approval)
                if (onRetry != null) {
                    LensSecondaryButton(
                        text = stringResource(R.string.conversa_retry),
                        onClick = onRetry,
                        icon = R.drawable.ic_send,
                    )
                }
            }
        }
        if (message.truncated) LensCaption(stringResource(R.string.conversa_state_truncated))
    }
}

/** Mostra o texto e os anexos do pedido interrompido. Só repete depois desta revisão, por toque explícito. */
@Composable
private fun ReviewRequest(request: ChatMessage, onRepeat: () -> Unit) {
    var open by rememberSaveable(request.id) { mutableStateOf(false) }
    LensListRow(
        headline = stringResource(R.string.conversa_review_request),
        supporting = stringResource(R.string.conversa_review_request_hint),
        leading = { LensTile(icon = R.drawable.ic_clock) },
        horizontalPadding = 0.dp,
        trailing = { if (!open) ChevronIcon() },
        onClick = { open = !open },
    )
    if (open) {
        LensCard {
            Text(text = request.text, style = LensTheme.type.body, color = LensTheme.colors.text)
            request.attachments.forEach { LensCaption(stringResource(R.string.conversa_attachment_chip, it.name, formatAttachmentBytes(it.bytes))) }
        }
        LensSecondaryButton(
            text = stringResource(R.string.conversa_repeat_request),
            onClick = onRepeat,
            icon = R.drawable.ic_send,
        )
    }
}

/** Texto de uma falha de envio ou de login. Falhas de login têm texto próprio. */
fun agentFailureMessage(failure: AgentFailure): Int = when (failure) {
    AgentFailure.BrowserUnavailable -> R.string.failure_browser
    AgentFailure.LoginTimedOut -> R.string.failure_login_timeout
    AgentFailure.StorageUnavailable -> R.string.failure_storage
    else -> failureMessage(failure.toFailureReason())
}

/** Texto do motivo de um envio que não foi iniciado. Nada foi enviado em nenhum desses casos. */
fun sendFailureNotice(outcome: SendOutcome): Int = when (outcome) {
    SendOutcome.AccountUnavailable -> R.string.conversa_account_unavailable
    SendOutcome.ModelRetired -> R.string.contas_model_removed
    SendOutcome.RedactionFailed -> R.string.send_dialog_redaction
    SendOutcome.EmptyText -> R.string.conversa_empty_send
    SendOutcome.TooLarge -> R.string.conversa_too_large
    SendOutcome.PreviewInvalidated -> R.string.conversa_preview_invalidated
    SendOutcome.AttachmentsNeedReattach -> R.string.conversa_retry_reattach_required
    SendOutcome.AttachNotSupported -> R.string.conversa_attach_unsupported
    SendOutcome.SkillUnavailable -> R.string.skill_unavailable
    SendOutcome.SkillVersionChanged -> R.string.skill_version_changed
    SendOutcome.ReviewPending -> R.string.skill_review_pending
    SendOutcome.SourceBlocked -> R.string.source_send_blocked
    SendOutcome.SourceUnconfirmed -> R.string.source_send_unconfirmed
    SendOutcome.OriginsChanged -> R.string.origins_changed_review
    else -> R.string.contas_new_conversation_failed
}

/** Aviso para falha ao preparar envio com anexos, ou 0 quando não há aviso a exibir. */
fun prepareFailureNotice(outcome: PrepareOutcome): Int = when (outcome) {
    PrepareOutcome.EmptyText -> R.string.conversa_empty_send
    PrepareOutcome.TooLarge -> R.string.conversa_too_large
    PrepareOutcome.AccountUnavailable -> R.string.conversa_account_unavailable
    PrepareOutcome.RedactionFailed -> R.string.send_dialog_redaction
    PrepareOutcome.Stale -> R.string.conversa_preview_stale
    PrepareOutcome.AttachNotSupported -> R.string.conversa_attach_unsupported
    PrepareOutcome.ModelRetired -> R.string.contas_model_removed
    PrepareOutcome.SourceBlocked -> R.string.source_send_blocked
    PrepareOutcome.SourceUnconfirmed -> R.string.source_send_unconfirmed
    is PrepareOutcome.Ready, PrepareOutcome.Busy, PrepareOutcome.SessionMissing -> 0
}

/** Aviso para falha de envio direto (sem prévia), ou 0 quando o estado não deve exibir aviso. */
fun directSendFailureNotice(outcome: SendOutcome): Int = when (outcome) {
    SendOutcome.EmptyText -> R.string.conversa_empty_send
    SendOutcome.TooLarge -> R.string.conversa_too_large
    SendOutcome.AccountUnavailable -> R.string.conversa_account_unavailable
    SendOutcome.RedactionFailed -> R.string.send_dialog_redaction
    SendOutcome.AttachNotSupported -> R.string.conversa_attach_unsupported
    SendOutcome.ModelRetired -> R.string.contas_model_removed
    SendOutcome.SkillUnavailable -> R.string.skill_unavailable
    SendOutcome.SkillVersionChanged -> R.string.skill_version_changed
    SendOutcome.ReviewPending -> R.string.skill_review_pending
    SendOutcome.OriginsChanged -> R.string.origins_changed_review
    is SendOutcome.Started,
    SendOutcome.Busy,
    SendOutcome.SessionMissing,
    SendOutcome.NothingToResend,
    SendOutcome.PreviewInvalidated,
    SendOutcome.AttachmentsNeedReattach,
    SendOutcome.LocalOnly,
    SendOutcome.SourceBlocked,
    SendOutcome.SourceUnconfirmed,
    -> 0
}

/** Retorna true quando a prévia preparada não corresponde mais à sessão ou ao rascunho atuais. */
fun isPreparedSendStale(
    prepared: PreparedChatSend,
    session: ChatSession?,
    draft: String,
): Boolean = session == null ||
    prepared.draftRevision != session.draftRevision ||
    prepared.rawText != draft.trim() ||
    prepared.account != session.account ||
    prepared.modelId != session.modelId

/** Retorna true quando a última mensagem da sessão pode ser reenviada. */
fun canRetryMessage(session: ChatSession, message: ChatMessage): Boolean = session.activeRequestId == null &&
    message.id == session.messages.lastOrNull()?.id &&
    message.state.canResend()

private const val COPY_CONFIRM_MS = 2_000L

fun attachmentFeedbackMessage(reason: AttachmentFeedbackReason): Int = when (reason) {
    AttachmentFeedbackReason.UnsupportedUri -> R.string.attach_error_unsupported
    AttachmentFeedbackReason.OwnContent -> R.string.attach_error_own
    AttachmentFeedbackReason.TooLarge -> R.string.attach_error_too_large
    AttachmentFeedbackReason.Binary -> R.string.attach_error_binary
    AttachmentFeedbackReason.PermissionDenied -> R.string.attach_error_permission
    AttachmentFeedbackReason.NotFound -> R.string.attach_error_not_found
    AttachmentFeedbackReason.ReadFailed -> R.string.attach_error_read
    AttachmentFeedbackReason.TotalTooLarge -> R.string.attach_error_total
    AttachmentFeedbackReason.TooManyChars -> R.string.attach_error_too_many_chars
    AttachmentFeedbackReason.PickerUnavailable -> R.string.conversa_attach_picker_unavailable
}

/** Link de uso do provedor. Só https; qualquer outro endereço não abre. */
@Composable
private fun UsageLinkButton(url: String) {
    val context = LocalContext.current
    if (!url.startsWith("https://")) return
    TextButton(onClick = {
        try {
            context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).addCategory(Intent.CATEGORY_BROWSABLE))
        } catch (missing: android.content.ActivityNotFoundException) {
            Unit
        }
    }) {
        Text(text = stringResource(R.string.conversa_usage_link), style = LensTheme.type.caption, color = LensTheme.colors.accent)
    }
}

/**
 * Prévia obrigatória antes de enviar com anexo: mostra destino (conta e modelo), nome, tamanho e
 * conteúdo já mascarado. Permite expandir para ler o conteúdo inteiro em blocos roláveis sem
 * montar 200 mil caracteres em um único Text. Os botões de confirmação e cancelamento ficam fixos na base.
 */
@Composable
fun AttachmentSendPreviewPanel(
    prepared: PreparedChatSend,
    onConfirm: () -> Unit,
    onCancel: () -> Unit,
    modifier: Modifier = Modifier,
    compact: Boolean = false,
    scrollMaxHeight: Dp? = null,
) {
    val colors = LensTheme.colors
    val collapsedMaxLines = if (compact) 8 else 16
    val expandedMap = remember(prepared) { mutableStateMapOf<String, Boolean>() }
    val visualOverflowMap = remember(prepared) { mutableStateMapOf<String, Boolean>() }
    val preparedBlocks = remember(prepared) {
        prepared.attachments.map { attachment ->
            val lines = attachment.maskedText.lines()
            val chunks = chunkLinesForPreview(lines)
            Triple(attachment, lines, chunks)
        }
    }
    Column(modifier = modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        LensSectionTitle(text = stringResource(R.string.conversa_preview_title))
        val listModifier = if (scrollMaxHeight != null) {
            Modifier.fillMaxWidth().heightIn(max = scrollMaxHeight)
        } else {
            Modifier.fillMaxWidth().weight(1f)
        }
        LazyColumn(
            modifier = listModifier,
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            item(key = "destination") {
                LensCard {
                    LensCaption(stringResource(R.string.conversa_preview_destination))
                    Text(
                        text = "${prepared.accountName} · ${prepared.modelName}",
                        style = LensTheme.type.action,
                        color = colors.text,
                    )
                }
            }
            if (prepared.maskedUserText.isNotEmpty()) {
                item(key = "user-text") {
                    LensCard {
                        LensCaption(stringResource(R.string.send_dialog_content))
                        Text(
                            text = prepared.maskedUserText,
                            style = LensTheme.type.body,
                            color = colors.text,
                        )
                    }
                }
            }
            item(key = "attachments-header") {
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    LensCaption(stringResource(R.string.conversa_preview_attachments, prepared.attachments.size))
                    if (prepared.sensitive) {
                        LensCaption(stringResource(R.string.conversa_preview_masked_note))
                    }
                }
            }
            preparedBlocks.forEach { (attachment, lines, chunks) ->
                val isExpanded = expandedMap[attachment.id] == true
                val hasVisualOverflow = visualOverflowMap[attachment.id] == true
                val previewSnippet = lines.take(collapsedMaxLines).joinToString("\n").take(MAX_PREVIEW_CHUNK_CHARS)
                val snippetTruncated = previewSnippet.length < attachment.maskedText.length
                val canExpand = lines.size > collapsedMaxLines ||
                    chunks.size > 1 ||
                    hasVisualOverflow ||
                    snippetTruncated
                item(key = "att-head-${attachment.id}") {
                    LensCard {
                        Text(
                            text = stringResource(
                                R.string.conversa_attachment_chip,
                                attachment.name,
                                formatAttachmentBytes(attachment.bytes),
                            ),
                            style = LensTheme.type.caption,
                            fontWeight = FontWeight.SemiBold,
                            color = colors.accent,
                        )
                        if (!isExpanded) {
                            Spacer(Modifier.height(4.dp))
                            Text(
                                text = previewSnippet,
                                style = LensTheme.type.body,
                                color = colors.text,
                                maxLines = collapsedMaxLines,
                                onTextLayout = { result ->
                                    visualOverflowMap[attachment.id] = result.hasVisualOverflow
                                },
                            )
                            if (canExpand) {
                                Spacer(Modifier.height(4.dp))
                                if (lines.size > collapsedMaxLines) {
                                    LensCaption(
                                        stringResource(
                                            R.string.conversa_preview_lines_shown,
                                            minOf(collapsedMaxLines, lines.size),
                                            lines.size,
                                        ),
                                    )
                                } else {
                                    LensCaption(
                                        stringResource(R.string.conversa_preview_truncated_note),
                                    )
                                }
                            }
                        }
                        if (canExpand) {
                            TextButton(
                                onClick = { expandedMap[attachment.id] = !isExpanded },
                                modifier = Modifier.defaultMinSize(minHeight = 48.dp),
                            ) {
                                Text(
                                    text = stringResource(
                                        if (isExpanded) R.string.conversa_preview_collapse else R.string.conversa_preview_expand,
                                    ),
                                    style = LensTheme.type.caption,
                                    color = colors.accent,
                                )
                            }
                        }
                    }
                }
                if (isExpanded) {
                    items(
                        count = chunks.size,
                        key = { idx -> "att-chunk-${attachment.id}-$idx" },
                    ) { idx ->
                        Text(
                            text = chunks[idx],
                            style = LensTheme.type.body,
                            color = colors.text,
                            modifier = Modifier
                                .fillMaxWidth()
                                .background(colors.surface, RoundedCornerShape(10.dp))
                                .padding(horizontal = 12.dp, vertical = 6.dp),
                        )
                    }
                }
            }
            item(key = "origins") {
                InstructionOriginsSection(origins = prepared.origins)
            }
            item(key = "history-note") {
                LensCaption(stringResource(R.string.conversa_attach_history_note))
            }
        }
        LensPrimaryButton(
            text = stringResource(R.string.conversa_preview_confirm),
            onClick = onConfirm,
            icon = R.drawable.ic_send,
        )
        LensSecondaryButton(
            text = stringResource(R.string.action_cancel),
            onClick = onCancel,
        )
    }
}

private const val MAX_PREVIEW_LINES_PER_CHUNK = 30
private const val MAX_PREVIEW_CHUNK_CHARS = 2_000

private fun chunkLinesForPreview(lines: List<String>): List<String> {
    if (lines.isEmpty()) return listOf("")
    val result = ArrayList<String>()
    val current = StringBuilder()
    var lineCount = 0
    fun flush() {
        if (current.isNotEmpty() || lineCount > 0) {
            result += current.toString()
            current.clear()
            lineCount = 0
        }
    }
    for (line in lines) {
        if (line.length > MAX_PREVIEW_CHUNK_CHARS) {
            flush()
            var start = 0
            while (start < line.length) {
                val end = minOf(start + MAX_PREVIEW_CHUNK_CHARS, line.length)
                result += line.substring(start, end)
                start = end
            }
            continue
        }
        val extra = if (lineCount == 0) line.length else line.length + 1
        if (lineCount >= MAX_PREVIEW_LINES_PER_CHUNK || current.length + extra > MAX_PREVIEW_CHUNK_CHARS) {
            flush()
        }
        if (lineCount > 0) current.append('\n')
        current.append(line)
        lineCount++
    }
    flush()
    return result
}

/**
 * Campo e envio da conversa. Com pedido ativo o envio some e "Cancelar resposta" aparece. Um segundo toque
 * não cria outra requisição: a sessão recusa o envio enquanto houver um pedido.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun AgentComposer(
    value: String,
    onValueChange: (String) -> Unit,
    busy: Boolean,
    onSend: () -> Unit,
    onCancel: () -> Unit,
    modifier: Modifier = Modifier,
    preparing: Boolean = false,
    /** Conversa anterior ainda sendo lida: dá para escrever, mas não enviar. */
    loading: Boolean = false,
    attachments: List<Attachment> = emptyList(),
    onAttach: (() -> Unit)? = null,
    attachEnabled: Boolean = true,
    attachDisabledReason: String? = null,
    onRemoveAttachment: ((String) -> Unit)? = null,
    onSkills: (() -> Unit)? = null,
) {
    val colors = LensTheme.colors
    val canSend = !busy && !preparing && !loading && (value.isNotBlank() || attachments.isNotEmpty())
    val cramped = keyboardFillsWindow()
    Column(modifier = modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (attachments.isNotEmpty()) {
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                attachments.forEach { attachment ->
                    LensChip(
                        label = stringResource(
                            R.string.conversa_attachment_chip,
                            attachment.name,
                            formatAttachmentBytes(attachment.bytes),
                        ),
                        onRemove = if (busy || preparing) {
                            null
                        } else {
                            { onRemoveAttachment?.invoke(attachment.id) }
                        },
                        removeContentDescription = stringResource(R.string.remove_attachment_cd, attachment.name),
                    )
                }
            }
            LensCaption(stringResource(R.string.conversa_attach_history_note))
        }
        if (preparing) {
            LensCaption(stringResource(R.string.conversa_preparing_preview))
        }
        if (!attachEnabled && !attachDisabledReason.isNullOrBlank()) {
            LensCaption(attachDisabledReason)
        }
        OutlinedTextField(
            value = value,
            onValueChange = onValueChange,
            modifier = Modifier.fillMaxWidth(),
            enabled = !busy && !preparing,
            minLines = if (cramped) 1 else 2,
            maxLines = if (cramped) 1 else 6,
            shape = RoundedCornerShape(16.dp),
            placeholder = { Text(text = stringResource(R.string.conversa_composer_hint), style = LensTheme.type.body) },
            textStyle = LensTheme.type.body.copy(color = colors.text),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
            keyboardActions = KeyboardActions(onSend = { if (canSend) onSend() }),
            colors = OutlinedTextFieldDefaults.colors(
                focusedBorderColor = colors.accent,
                unfocusedBorderColor = colors.divider,
                focusedContainerColor = colors.surface,
                unfocusedContainerColor = colors.surface,
                disabledContainerColor = colors.surface,
                disabledBorderColor = colors.divider,
                cursorColor = colors.accent,
            ),
        )
        if (busy) {
            LensSecondaryButton(text = stringResource(R.string.conversa_cancel), onClick = onCancel)
        } else {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (onAttach != null) {
                    LensIconButton(
                        painter = painterResource(R.drawable.ic_plus),
                        contentDescription = stringResource(R.string.conversa_attach_cd),
                        onClick = onAttach,
                        enabled = attachEnabled && !preparing && !loading,
                        modifier = Modifier.defaultMinSize(minWidth = 48.dp, minHeight = 48.dp),
                    )
                }
                if (onSkills != null) {
                    LensIconButton(
                        painter = painterResource(R.drawable.ic_bolt),
                        contentDescription = stringResource(R.string.skill_choose),
                        onClick = onSkills,
                        enabled = !preparing && !loading,
                        modifier = Modifier.defaultMinSize(minWidth = 48.dp, minHeight = 48.dp),
                    )
                }
                LensPrimaryButton(
                    text = stringResource(R.string.conversa_send),
                    onClick = onSend,
                    enabled = canSend,
                    icon = R.drawable.ic_send,
                    modifier = Modifier.weight(1f),
                )
            }
        }
    }
}
