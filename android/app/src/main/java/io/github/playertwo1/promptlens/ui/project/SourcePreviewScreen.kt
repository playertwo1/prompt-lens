package io.github.playertwo1.promptlens.ui.project

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.DraftAttachOutcome
import io.github.playertwo1.promptlens.agent.SessionStore
import io.github.playertwo1.promptlens.core.TokenEncoding
import io.github.playertwo1.promptlens.core.redactSecretsDetailed
import io.github.playertwo1.promptlens.editor.AttachOutcome
import io.github.playertwo1.promptlens.editor.Attachment
import io.github.playertwo1.promptlens.editor.AttachmentKind
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.budgetForLevel
import io.github.playertwo1.promptlens.editor.estimateTokens
import io.github.playertwo1.promptlens.sources.DriveClient
import io.github.playertwo1.promptlens.sources.DriveFlow
import io.github.playertwo1.promptlens.sources.GitHubLinker
import io.github.playertwo1.promptlens.sources.ProjectSources
import io.github.playertwo1.promptlens.sources.SourceAttachmentId
import io.github.playertwo1.promptlens.sources.SourceKind
import io.github.playertwo1.promptlens.sources.SourceReadResult
import io.github.playertwo1.promptlens.sources.SourceRef
import io.github.playertwo1.promptlens.sources.SourceState
import io.github.playertwo1.promptlens.sources.endsAccess
import io.github.playertwo1.promptlens.sources.excerptsOf
import io.github.playertwo1.promptlens.sources.joinExcerpts
import io.github.playertwo1.promptlens.ui.agent.clockTime
import io.github.playertwo1.promptlens.ui.agent.dayName
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensChip
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensProgress
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.editor.LensScreenTitle
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.UUID

private val MASKED = Regex("""\[REDACTED[^\]\n]*]""")
private val READ_AT = DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm")

/** Leitura pronta para a tela. O texto já está mascarado: o que se vê é o que pode ser enviado. */
private class Loaded(val result: SourceReadResult, val excerpts: List<String>)

/** Prévia de contexto (A10): a pessoa marca trechos e escolhe o destino. Nada é enviado daqui. */
@Composable
internal fun SourcePreviewContent(
    sources: ProjectSources,
    gitHub: GitHubLinker,
    sessions: SessionStore,
    editor: EditorSession,
    projectId: String,
    sourceId: String,
    /** Destino usado: id da conversa, ou nulo para o editor. */
    onUsed: (String?) -> Unit,
    onClosed: () -> Unit,
) {
    val state by sources.state.collectAsStateWithLifecycle()
    val flow by sources.flow.collectAsStateWithLifecycle()
    val source = state.sources.firstOrNull { it.projectId == projectId && it.id == sourceId }
    DriveConsentHost(sources, projectId)
    if (source == null) {
        LensNote(stringResource(R.string.source_missing))
        return
    }
    var loaded by remember { mutableStateOf<Loaded?>(null) }
    var attempt by rememberSaveable { mutableIntStateOf(0) }
    var useCopy by rememberSaveable { mutableStateOf(false) }
    var selected by rememberSaveable { mutableStateOf(listOf<Int>()) }
    var selectedRevision by rememberSaveable { mutableStateOf<String?>(null) }
    val waitingGoogle = (flow as? DriveFlow.Working)?.projectId == projectId

    LaunchedEffect(sourceId, attempt, useCopy, waitingGoogle, source.revision) {
        if (waitingGoogle) return@LaunchedEffect
        loaded = null
        val result = sources.read(source, allowStale = useCopy)
        val excerpts = withContext(Dispatchers.Default) {
            // Falha de mascaramento não mostra nem oferece o conteúdo.
            runCatching { excerptsOf(redactSecretsDetailed(result.content.orEmpty()).text) }.getOrNull()
        }
        if (selectedRevision != result.source.revision) {
            selected = emptyList()
            selectedRevision = result.source.revision
        }
        loaded = if (excerpts == null) {
            Loaded(result.copy(state = SourceState.Failed(reason = "redaction"), content = null), emptyList())
        } else {
            Loaded(result, excerpts)
        }
    }

    val current = loaded
    LazyColumn(modifier = Modifier.fillMaxSize()) {
        item {
            LensScreenTitle(text = source.name)
            Row(modifier = Modifier.fillMaxWidth().padding(bottom = 14.dp), horizontalArrangement = Arrangement.SpaceBetween) {
                LensChip(label = stringResource(source.kind.title()), icon = source.kind.icon())
                Spacer(Modifier.size(8.dp))
                LensChip(
                    label = stringResource(R.string.source_revision, shortRevision((current?.result?.source ?: source).revision)),
                    icon = R.drawable.ic_clock,
                    modifier = Modifier.weight(1f, fill = false),
                )
            }
        }
        if (current == null) {
            item {
                LensCaption(stringResource(R.string.source_loading), Modifier.padding(vertical = 10.dp))
                LensProgress(fraction = null)
            }
        } else if (current.result.content == null) {
            item {
                Unreadable(
                    result = current.result,
                    onRetry = {
                        useCopy = false
                        attempt++
                    },
                    onUseCopy = { useCopy = true },
                    onReconnect = {
                        when (source.kind) {
                            SourceKind.Drive -> sources.connect(projectId, source.account)
                            SourceKind.GitHub -> {
                                gitHub.signInAgain(projectId)
                                onClosed()
                            }
                        }
                    },
                )
                (flow as? DriveFlow.Failed)?.takeIf { it.projectId == projectId }?.let {
                    LensNote(stringResource(it.reason.message()), Modifier.padding(top = 12.dp), LensTheme.colors.error)
                }
            }
        } else {
            item { ReadNotes(current.result) }
            if (source.kind == SourceKind.GitHub && !current.result.stale) {
                item { GitHubUpdate(sources, source, current.result.content.orEmpty()) }
            }
            if (current.excerpts.isEmpty()) {
                item { LensCaption(stringResource(R.string.source_empty), Modifier.padding(vertical = 10.dp)) }
            } else {
                item {
                    FlowRow(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        itemVerticalAlignment = Alignment.CenterVertically,
                    ) {
                        LensCaption(stringResource(R.string.source_excerpts))
                        val all = selected.size == current.excerpts.size
                        TextButton(onClick = { selected = if (all) emptyList() else current.excerpts.indices.toList() }) {
                            Text(stringResource(if (all) R.string.source_clear_all else R.string.source_select_all))
                        }
                    }
                }
                itemsIndexed(current.excerpts, key = { index, _ -> index }) { index, excerpt ->
                    ExcerptCard(
                        text = excerpt,
                        selected = index in selected,
                        onToggle = { on -> selected = if (on) selected + index else selected - index },
                    )
                }
                if (selected.isNotEmpty()) {
                    item {
                        UseExcerpts(
                            text = joinExcerpts(current.excerpts, selected.toSet()),
                            source = current.result.source,
                            readAt = readTime(current.result),
                            stale = current.result.stale,
                            sessions = sessions,
                            editor = editor,
                            onUsed = onUsed,
                        )
                    }
                }
            }
        }
        item { Unlink(sources, source, onClosed) }
    }
}

/** Quando o conteúdo mostrado saiu da origem: agora, ou na data da cópia aceita sem rede. */
private fun readTime(result: SourceReadResult): Long = (result.state as? SourceState.Offline)?.copiaDe ?: result.source.readAt ?: System.currentTimeMillis()

@Composable
private fun ReadNotes(result: SourceReadResult) {
    val spaced = Modifier.padding(bottom = 10.dp)
    if (result.stale) {
        val at = readTime(result)
        LensNote(
            stringResource(R.string.source_stale_note, dayName(at, System.currentTimeMillis()), clockTime(at)),
            spaced,
            LensTheme.colors.approval,
        )
    }
    if (result.revisionChanged) LensNote(stringResource(R.string.source_changed), spaced)
    if (result.truncated) LensNote(stringResource(R.string.source_truncated), spaced, LensTheme.colors.approval)
    if (result.warning == DriveClient.SHEET_FIRST_TAB_WARNING) {
        LensNote(stringResource(R.string.source_first_tab), spaced, LensTheme.colors.approval)
    }
}

@Composable
private fun Unreadable(
    result: SourceReadResult,
    onRetry: () -> Unit,
    onUseCopy: () -> Unit,
    onReconnect: () -> Unit,
) {
    val state = result.state
    val copyFrom = (state as? SourceState.Offline)?.copiaDe
    val message = if (copyFrom != null) {
        stringResource(R.string.source_offline_copy, dayName(copyFrom, System.currentTimeMillis()), clockTime(copyFrom))
    } else {
        stringResource(stateMessage(state) ?: R.string.source_failed)
    }
    LensNote(message, borderColor = if (state.endsAccess()) LensTheme.colors.error else LensTheme.colors.approval)
    Spacer(Modifier.height(14.dp))
    when {
        copyFrom != null -> {
            LensPrimaryButton(stringResource(R.string.source_retry), onRetry)
            Spacer(Modifier.height(8.dp))
            LensSecondaryButton(stringResource(R.string.source_offline_use), onUseCopy)
        }
        state.endsAccess() -> LensPrimaryButton(stringResource(R.string.source_reconnect), onReconnect)
        state != SourceState.Unsupported -> LensPrimaryButton(stringResource(R.string.source_retry), onRetry)
    }
}

@Composable
private fun ExcerptCard(text: String, selected: Boolean, onToggle: (Boolean) -> Unit) {
    val colors = LensTheme.colors
    val shape = LensTheme.shapes.panel
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(bottom = 10.dp)
            .clip(shape)
            .background(if (selected) colors.accent.copy(alpha = 0.10f) else colors.surface)
            .border(1.dp, if (selected) colors.accent.copy(alpha = 0.5f) else colors.divider, shape)
            .toggleable(value = selected, role = Role.Checkbox, onValueChange = onToggle)
            .padding(16.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(text = text, style = LensTheme.type.body, color = colors.text, modifier = Modifier.weight(1f))
        Icon(
            painter = painterResource(if (selected) R.drawable.ic_check else R.drawable.ic_plus),
            contentDescription = null,
            tint = if (selected) colors.accent else colors.textSecondary,
            modifier = Modifier.size(20.dp),
        )
    }
}

/** Resumo do que foi marcado, destino e a ação de incluir no rascunho. */
@Composable
private fun UseExcerpts(
    text: String,
    source: SourceRef,
    readAt: Long,
    stale: Boolean,
    sessions: SessionStore,
    editor: EditorSession,
    onUsed: (String?) -> Unit,
) {
    val all by sessions.sessions.collectAsStateWithLifecycle()
    val editorState by editor.state.collectAsStateWithLifecycle()
    val chats = all.filter { it.projectId == source.projectId }.take(MAX_DESTINATIONS)
    var destination by rememberSaveable { mutableStateOf<String?>(null) }
    var problem by remember { mutableIntStateOf(0) }
    val masked = remember(text) { MASKED.findAll(text).count() }
    val chosen = chats.firstOrNull { it.id == destination }

    if (masked > 0) {
        LensListRow(
            headline = pluralStringResource(R.plurals.source_masked, masked, masked),
            supporting = stringResource(R.string.source_masked_detail),
            leading = { LensTile(R.drawable.ic_lock) },
            horizontalPadding = 0.dp,
        )
    }
    LensCaption(stringResource(R.string.source_destination), Modifier.padding(top = 10.dp))
    DestinationRow(
        name = stringResource(R.string.source_dest_editor),
        detail = stringResource(R.string.source_dest_editor_detail),
        icon = R.drawable.ic_spark,
        selected = chosen == null,
        onSelect = { destination = null },
    )
    chats.forEach { chat: ChatSession ->
        RowDivider()
        DestinationRow(
            name = chat.title.ifEmpty { stringResource(R.string.agents_untitled) },
            detail = stringResource(R.string.source_dest_chat_detail, chat.accountName),
            icon = R.drawable.ic_nav_chat,
            selected = chosen?.id == chat.id,
            onSelect = { destination = chat.id },
        )
    }
    val tokenEncoding by editor.tokenEncoding.collectAsStateWithLifecycle()
    val tokens by produceState<Int?>(initialValue = null, text, tokenEncoding) {
        value = null
        value = estimateSourceTokens(text, tokenEncoding)
    }
    val budgetDisplay = sourceBudgetDisplay(
        tokens = tokens,
        targetingEditor = chosen == null,
        editorBudget = budgetForLevel(editorState.draft.level),
    )
    val budgetCaption = when {
        budgetDisplay.tokens == null -> stringResource(R.string.source_budget_estimating)
        budgetDisplay.overBudget -> stringResource(R.string.source_budget_over, budgetDisplay.tokens)
        else -> stringResource(R.string.source_budget, budgetDisplay.tokens)
    }
    LensCaption(
        budgetCaption,
        Modifier.padding(top = 10.dp, bottom = 12.dp),
    )
    LensNote(stringResource(R.string.source_only_selected))
    if (problem != 0) LensNote(stringResource(problem), Modifier.padding(top = 10.dp), LensTheme.colors.error)
    val readLabel = remember(readAt) { READ_AT.format(Instant.ofEpochMilli(readAt).atZone(ZoneId.systemDefault())) }
    val name = stringResource(
        R.string.source_attachment_name,
        listOfNotNull(source.container, source.path ?: source.name).joinToString("-").replace('/', '-').replace('\\', '-'),
        stringResource(source.kind.title()),
        shortRevision(source.revision),
        readLabel,
    )
    LensPrimaryButton(
        text = stringResource(R.string.source_use),
        icon = R.drawable.ic_plus,
        modifier = Modifier.padding(top = 16.dp),
        onClick = {
            val attachment = Attachment(
                id = SourceAttachmentId(source.id, stale, UUID.randomUUID().toString()).encode(),
                name = name,
                kind = AttachmentKind.File,
                text = text,
            )
            problem = if (chosen == null) {
                if (editor.addAttachment(attachment) == AttachOutcome.TotalTooLarge) R.string.source_use_too_large else 0
            } else {
                when (sessions.addDraftAttachment(chosen.id, null, attachment)) {
                    DraftAttachOutcome.Added, DraftAttachOutcome.Duplicate -> 0
                    DraftAttachOutcome.TotalTooLarge, DraftAttachOutcome.TooManyChars -> R.string.source_use_too_large
                    DraftAttachOutcome.Stale, DraftAttachOutcome.SessionMissing -> R.string.source_use_failed
                }
            }
            if (problem == 0) onUsed(chosen?.id)
        },
    )
}

private const val MAX_DESTINATIONS = 5

internal data class SourceBudgetDisplay(
    val tokens: Int?,
    val overBudget: Boolean,
)

internal fun sourceBudgetDisplay(
    tokens: Int?,
    targetingEditor: Boolean,
    editorBudget: Int,
): SourceBudgetDisplay = SourceBudgetDisplay(
    tokens = tokens,
    overBudget = tokens != null && targetingEditor && tokens > editorBudget,
)

internal suspend fun estimateSourceTokens(
    text: String,
    tokenEncoding: TokenEncoding,
    dispatcher: CoroutineDispatcher = Dispatchers.Default,
    estimator: (String, TokenEncoding) -> Int = ::estimateTokens,
): Int = withContext(dispatcher) { estimator(text, tokenEncoding) }

@Composable
private fun DestinationRow(name: String, detail: String, icon: Int, selected: Boolean, onSelect: () -> Unit) {
    LensListRow(
        headline = name,
        supporting = detail,
        leading = { LensTile(icon, tint = if (selected) LensTheme.colors.accent else LensTheme.colors.text) },
        trailing = {
            if (selected) {
                Icon(painterResource(R.drawable.ic_check), null, Modifier.size(20.dp), LensTheme.colors.accent)
            }
        },
        modifier = Modifier.selectable(selected = selected, role = Role.RadioButton, onClick = onSelect),
        horizontalPadding = 0.dp,
    )
}

@Composable
private fun Unlink(sources: ProjectSources, source: SourceRef, onClosed: () -> Unit) {
    val scope = rememberCoroutineScope()
    var asking by rememberSaveable { mutableStateOf(false) }
    var failed by remember { mutableStateOf(false) }
    if (failed) LensNote(stringResource(R.string.drive_fail_save), Modifier.padding(top = 12.dp), LensTheme.colors.error)
    TextButton(onClick = { asking = true }, modifier = Modifier.padding(vertical = 14.dp)) {
        Text(stringResource(R.string.source_unlink), color = LensTheme.colors.textSecondary)
    }
    if (asking) {
        ConfirmDialog(
            title = stringResource(R.string.source_unlink_title),
            body = stringResource(R.string.source_unlink_body),
            confirm = stringResource(R.string.source_unlink_confirm),
            onConfirm = {
                asking = false
                scope.launch { if (sources.unlink(source)) onClosed() else failed = true }
            },
            onDismiss = { asking = false },
        )
    }
}
