package io.github.playertwo1.promptlens.ui.library

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.DiffLineKind
import io.github.playertwo1.promptlens.core.MAX_QUICK_TEXT_CHARS
import io.github.playertwo1.promptlens.core.MAX_QUICK_TITLE_CHARS
import io.github.playertwo1.promptlens.core.MAX_RULE_CHARS
import io.github.playertwo1.promptlens.core.QuickPrompt
import io.github.playertwo1.promptlens.core.QuickPromptRevision
import io.github.playertwo1.promptlens.core.Rule
import io.github.playertwo1.promptlens.core.StarterLanguage
import io.github.playertwo1.promptlens.core.diffLines
import io.github.playertwo1.promptlens.core.runQuick
import io.github.playertwo1.promptlens.core.starterPack
import io.github.playertwo1.promptlens.editor.phoneVariables
import io.github.playertwo1.promptlens.library.LibraryRepository
import io.github.playertwo1.promptlens.library.LibraryState
import io.github.playertwo1.promptlens.library.LibraryStatus
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensEditorField
import io.github.playertwo1.promptlens.ui.components.LensEmptyState
import io.github.playertwo1.promptlens.ui.components.LensIconButton
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensProgress
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.components.previewLine
import io.github.playertwo1.promptlens.ui.editor.LensScreenTitle
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import java.time.Instant
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

/** Quantidade de atalhos de teclado do Prompts rápidos (slots 1..8). */
private const val SLOT_COUNT = 8

/** Ids do pacote inicial, iguais nos dois idiomas. */
private val STARTER_IDS: List<String> by lazy { starterPack(StarterLanguage.PT_BR, 0L).prompts.map { it.id } }

/** Corpo de uma tela da biblioteca na área raiz: rola e respeita a margem, como as demais áreas. */
@Composable
fun LibraryPage(content: @Composable ColumnScope.() -> Unit) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(start = 20.dp, end = 20.dp, bottom = 14.dp),
        content = content,
    )
}

/** Aviso de situação do arquivo da biblioteca: leitura, versão futura, corrupção ou gravação. */
@Composable
private fun LibraryNotice(state: LibraryState) {
    val text = when {
        state.status == LibraryStatus.ReadFailed -> stringResource(R.string.library_notice_read_failed)
        state.status == LibraryStatus.UnsupportedVersion -> stringResource(R.string.library_notice_unsupported)
        state.status == LibraryStatus.RecoveredFromCorrupt -> stringResource(R.string.library_notice_recovered)
        state.saveFailed -> stringResource(R.string.library_notice_save_failed)
        else -> null
    } ?: return
    LensNote(text = text, modifier = Modifier.padding(bottom = 12.dp))
}

/** Início da Biblioteca: baralho com os prompts mais à mão e as listas de Prompts rápidos, Regras e Skills. */
@Composable
fun LibraryHomeContent(
    state: LibraryState,
    onOpenPrompts: () -> Unit,
    onOpenRules: () -> Unit,
    onOpenSkills: () -> Unit,
    onInsertPrompt: (QuickPrompt) -> Unit = {},
    onEditPrompt: (QuickPrompt) -> Unit = {},
) {
    val colors = LensTheme.colors
    LensScreenTitle(text = stringResource(R.string.area_biblioteca))
    LibraryNotice(state)
    val deck = remember(state.quick.prompts) { deckPrompts(state.quick.prompts) }
    if (deck.isNotEmpty()) {
        PromptDeck(deck, onUse = onInsertPrompt, onEdit = onEditPrompt, modifier = Modifier.padding(bottom = 14.dp))
    }
    LensListRow(
        headline = stringResource(R.string.library_prompts_title),
        supporting = stringResource(R.string.library_prompts_detail, state.quick.prompts.size),
        leading = { LensTile(icon = R.drawable.ic_spark, tint = colors.accent) },
        onClick = onOpenPrompts,
        horizontalPadding = 0.dp,
    )
    LensListRow(
        headline = stringResource(R.string.library_rules_title),
        supporting = stringResource(R.string.library_rules_detail, state.rules.count { it.enabled }),
        leading = { LensTile(icon = R.drawable.ic_file, tint = colors.accent) },
        onClick = onOpenRules,
        horizontalPadding = 0.dp,
    )
    LensListRow(
        headline = stringResource(R.string.library_skills_title),
        supporting = stringResource(R.string.library_skills_detail),
        leading = { LensTile(icon = R.drawable.ic_bolt, tint = colors.accent) },
        onClick = onOpenSkills,
        horizontalPadding = 0.dp,
    )
}

/** Lista de prompts rápidos: slots 1..8 primeiro (um toque insere no editor), depois os demais. */
@Composable
fun QuickPromptsContent(
    state: LibraryState,
    onOpenPrompt: (String?, Int?) -> Unit,
    onInsertPrompt: (QuickPrompt) -> Unit = {},
    onRestoreStarters: () -> Unit = {},
) {
    val colors = LensTheme.colors
    val prompts = state.quick.prompts
    LensScreenTitle(text = stringResource(R.string.library_prompts_title))
    LibraryNotice(state)
    LensCaption(text = stringResource(R.string.quick_caption))
    LensSectionTitle(text = stringResource(R.string.quick_shortcuts))
    for (slot in 1..SLOT_COUNT) {
        val pinned = prompts.firstOrNull { it.pinSlot == slot }
        LensListRow(
            headline = pinned?.title ?: stringResource(R.string.quick_slot_empty),
            supporting = stringResource(R.string.quick_slot_label, slot),
            leading = {
                Box(
                    modifier = Modifier
                        .size(42.dp)
                        .background(colors.navigation, RoundedCornerShape(14.dp)),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = "%02d".format(slot),
                        style = LensTheme.type.caption,
                        fontWeight = FontWeight.Bold,
                        color = if (pinned != null) colors.accent else colors.textSecondary,
                    )
                }
            },
            trailing = pinned?.let { prompt ->
                {
                    LensIconButton(
                        painter = painterResource(R.drawable.ic_lens_edit),
                        contentDescription = stringResource(R.string.quick_edit_prompt_cd, prompt.title),
                        onClick = { onOpenPrompt(prompt.id, slot) },
                        tint = colors.textSecondary,
                    )
                }
            },
            onClick = {
                if (pinned != null) {
                    onInsertPrompt(pinned)
                } else {
                    onOpenPrompt(null, slot)
                }
            },
            horizontalPadding = 0.dp,
        )
    }
    LensSectionTitle(text = stringResource(R.string.quick_others))
    val others = prompts.filter { it.pinSlot == null }.sortedByDescending { it.updatedAt }
    if (others.isEmpty()) {
        LensCaption(text = stringResource(R.string.quick_others_empty))
    }
    others.forEach { prompt ->
        LensListRow(
            headline = prompt.title,
            supporting = previewLine(prompt.text),
            trailing = {
                LensIconButton(
                    painter = painterResource(R.drawable.ic_lens_edit),
                    contentDescription = stringResource(R.string.quick_edit_prompt_cd, prompt.title),
                    onClick = { onOpenPrompt(prompt.id, null) },
                    tint = colors.textSecondary,
                )
            },
            onClick = { onInsertPrompt(prompt) },
            horizontalPadding = 0.dp,
        )
    }
    LensPrimaryButton(
        text = stringResource(R.string.quick_new),
        onClick = { onOpenPrompt(null, null) },
        modifier = Modifier.padding(top = 12.dp),
    )
    // Some assim que nada falta: quem já usava o app recebe os atalhos novos por aqui.
    if (state.writable && STARTER_IDS.any { id -> prompts.none { it.id == id } }) {
        LensSecondaryButton(
            text = stringResource(R.string.quick_restore_starters),
            onClick = onRestoreStarters,
            modifier = Modifier.padding(top = 10.dp),
        )
    }
}

/**
 * Editor de um prompt rápido. Criar ou editar, escolher o slot, inserir no editor (com variáveis
 * expandidas) e excluir com confirmação. O texto do editor não é gravado enquanto não houver Salvar.
 */
@Composable
fun PromptEditorContent(
    repo: LibraryRepository,
    promptId: String,
    initialSlot: Int?,
    onDone: () -> Unit,
    onInsert: (String) -> Unit,
) {
    val state by repo.state.collectAsStateWithLifecycle()
    val loadState = resolvePromptEditorLoadState(state, promptId, initialSlot)
    if (loadState is PromptEditorLoadState.Loading) {
        LensProgress(fraction = null, modifier = Modifier.padding(top = 12.dp))
        return
    }
    if (loadState is PromptEditorLoadState.Missing) {
        LensNote(text = stringResource(R.string.prompt_missing))
        return
    }
    val ready = loadState as PromptEditorLoadState.Ready
    val existing = ready.existing
    key(promptId) {
        val titleState = rememberTextFieldState(existing?.title.orEmpty())
        val textState = rememberTextFieldState(existing?.text.orEmpty())
        var slot by rememberSaveable { mutableIntStateOf(ready.initialSlot) }
        var confirmDelete by rememberSaveable { mutableStateOf(false) }
        var saveFailed by rememberSaveable { mutableStateOf(false) }
        var previewRevisionIndex by rememberSaveable { mutableIntStateOf(-1) }
        val validation = validatePromptDraft(titleState.text, textState.text)
        val limitError = when {
            validation.titleTooLong && validation.textTooLong ->
                stringResource(R.string.prompt_error_limits_exceeded, MAX_QUICK_TITLE_CHARS, MAX_QUICK_TEXT_CHARS)
            validation.titleTooLong ->
                stringResource(R.string.prompt_error_title_too_long, MAX_QUICK_TITLE_CHARS)
            validation.textTooLong ->
                stringResource(R.string.prompt_error_text_too_long, MAX_QUICK_TEXT_CHARS)
            else -> null
        }

        LibraryNotice(state)
        LensSectionTitle(text = stringResource(R.string.prompt_title_label))
        LensEditorField(
            state = titleState,
            placeholder = stringResource(R.string.prompt_title_placeholder),
            isError = validation.titleTooLong,
            minHeight = 56.dp,
            counter = stringResource(R.string.prompt_counter, validation.titleCount, MAX_QUICK_TITLE_CHARS),
            fieldDescription = stringResource(R.string.prompt_title_label),
            framed = false,
        )
        LensSectionTitle(text = stringResource(R.string.prompt_text_label), modifier = Modifier.padding(top = 12.dp))
        LensEditorField(
            state = textState,
            placeholder = stringResource(R.string.prompt_text_placeholder),
            isError = validation.textTooLong,
            minHeight = 200.dp,
            counter = stringResource(R.string.prompt_counter, validation.textCount, MAX_QUICK_TEXT_CHARS),
            fieldDescription = stringResource(R.string.prompt_text_label),
            framed = false,
        )
        if (limitError != null) {
            LensNote(
                text = limitError,
                borderColor = LensTheme.colors.error,
                modifier = Modifier.padding(top = 12.dp),
            )
        }
        LensSectionTitle(text = stringResource(R.string.prompt_slot_title), modifier = Modifier.padding(top = 12.dp))
        PromptSlotPicker(
            selectedSlot = slot,
            onSelect = { slot = it },
        )
        if (saveFailed) {
            LensNote(text = stringResource(R.string.library_notice_save_failed), modifier = Modifier.padding(top = 12.dp))
        }
        LensPrimaryButton(
            text = stringResource(R.string.prompt_save),
            enabled = validation.canSave,
            onClick = {
                val id = repo.savePrompt(existing?.id, titleState.text.toString().trim(), textState.text.toString())
                if (id == null) {
                    saveFailed = true
                } else {
                    if (slot != (existing?.pinSlot ?: 0)) repo.pinPrompt(id, slot.takeIf { it > 0 })
                    onDone()
                }
            },
            modifier = Modifier.padding(top = 16.dp),
        )
        if (existing != null) {
            LensSecondaryButton(
                text = stringResource(R.string.prompt_insert),
                enabled = textState.text.isNotBlank(),
                onClick = {
                    val livePrompt = buildLiveQuickPrompt(existing, textState.text)
                    onInsert(runQuick(livePrompt, phoneVariables(LocalDateTime.now())).text)
                },
                modifier = Modifier.padding(top = 10.dp),
            )
            LensSecondaryButton(
                text = stringResource(R.string.prompt_delete),
                onClick = { confirmDelete = true },
                modifier = Modifier.padding(top = 10.dp),
            )
            PromptRevisionHistorySection(
                revisions = existing.revisions,
                onSelectRevision = { previewRevisionIndex = it },
            )
        }
        val selectedRevision = existing?.revisions?.getOrNull(previewRevisionIndex)
        if (existing != null && selectedRevision != null) {
            PromptRevisionPreviewDialog(
                revision = selectedRevision,
                currentTitle = titleState.text.toString().trim(),
                currentText = textState.text.toString(),
                onRestore = {
                    val restored = repo.restorePromptRevision(existing.id, previewRevisionIndex)
                    previewRevisionIndex = -1
                    if (restored != null) {
                        titleState.setTextAndPlaceCursorAtEnd(restored.title)
                        textState.setTextAndPlaceCursorAtEnd(restored.text)
                        saveFailed = false
                    } else {
                        saveFailed = true
                    }
                },
                onDismiss = { previewRevisionIndex = -1 },
            )
        }
        if (confirmDelete && existing != null) {
            AlertDialog(
                onDismissRequest = { confirmDelete = false },
                title = { Text(stringResource(R.string.prompt_delete_title)) },
                text = { Text(stringResource(R.string.prompt_delete_body)) },
                confirmButton = {
                    TextButton(onClick = {
                        confirmDelete = false
                        repo.deletePrompt(existing.id)
                        onDone()
                    }) { Text(stringResource(R.string.prompt_delete_confirm)) }
                },
                dismissButton = {
                    TextButton(onClick = { confirmDelete = false }) { Text(stringResource(R.string.action_cancel)) }
                },
            )
        }
    }
}

private val REVISION_TIME_FORMATTER: DateTimeFormatter =
    DateTimeFormatter.ofLocalizedDateTime(FormatStyle.SHORT)

@Composable
private fun formatRevisionTimestamp(savedAt: Long): String {
    if (savedAt <= 0L) return stringResource(R.string.prompt_history_no_date)
    return remember(savedAt) {
        Instant.ofEpochMilli(savedAt)
            .atZone(ZoneId.systemDefault())
            .format(REVISION_TIME_FORMATTER)
    }
}

@Composable
private fun PromptRevisionHistorySection(
    revisions: List<QuickPromptRevision>,
    onSelectRevision: (Int) -> Unit,
) {
    LensSectionTitle(
        text = stringResource(R.string.prompt_history_title, revisions.size),
        modifier = Modifier.padding(top = 18.dp),
    )
    if (revisions.isEmpty()) {
        LensCaption(text = stringResource(R.string.prompt_history_empty))
        return
    }
    for (index in revisions.indices.reversed()) {
        val revision = revisions[index]
        val timestamp = formatRevisionTimestamp(revision.savedAt)
        LensListRow(
            headline = "$timestamp · ${revision.title}",
            supporting = previewLine(revision.text),
            onClick = { onSelectRevision(index) },
            horizontalPadding = 0.dp,
        )
    }
}

@Composable
private fun PromptRevisionPreviewDialog(
    revision: QuickPromptRevision,
    currentTitle: String,
    currentText: String,
    onRestore: () -> Unit,
    onDismiss: () -> Unit,
) {
    val colors = LensTheme.colors
    val timestamp = formatRevisionTimestamp(revision.savedAt)
    val lines = remember(revision.text, currentText) {
        diffLines(before = revision.text, after = currentText)
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.prompt_history_dialog_title, timestamp)) },
        text = {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(max = 360.dp)
                    .verticalScroll(rememberScrollState()),
            ) {
                if (revision.title != currentTitle) {
                    Text(
                        text = stringResource(R.string.prompt_history_title_changed, revision.title),
                        color = colors.textSecondary,
                        style = LensTheme.type.caption,
                        fontWeight = FontWeight.Medium,
                        modifier = Modifier.padding(bottom = 8.dp),
                    )
                }
                for (line in lines) {
                    val (prefix, textColor, bgColor) = when (line.kind) {
                        DiffLineKind.REMOVED -> Triple("- ", colors.error, colors.error.copy(alpha = 0.12f))
                        DiffLineKind.ADDED -> Triple("+ ", colors.success, colors.success.copy(alpha = 0.12f))
                        DiffLineKind.UNCHANGED -> Triple("  ", colors.text, colors.surface.copy(alpha = 0f))
                    }
                    Text(
                        text = "$prefix${line.text}",
                        color = textColor,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 12.sp,
                        lineHeight = 17.sp,
                        modifier = Modifier
                            .fillMaxWidth()
                            .background(bgColor, RoundedCornerShape(4.dp))
                            .padding(horizontal = 6.dp, vertical = 2.dp),
                    )
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onRestore) {
                Text(stringResource(R.string.prompt_history_restore))
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.action_cancel))
            }
        },
    )
}

/** Regras globais: ligar, desligar, editar e excluir. Regras desligadas não entram no envio. */
@Composable
fun RulesContent(repo: LibraryRepository, state: LibraryState) {
    var editorOpen by rememberSaveable { mutableStateOf(false) }
    var editingId by rememberSaveable { mutableStateOf<String?>(null) }
    var saveFailed by rememberSaveable { mutableStateOf(false) }
    LensScreenTitle(text = stringResource(R.string.library_rules_title))
    LibraryNotice(state)
    LensCaption(text = stringResource(R.string.rules_caption), modifier = Modifier.padding(bottom = 16.dp))
    if (editorOpen) {
        key(editingId) {
            val existing = state.rules.firstOrNull { it.id == editingId }
            RuleEditor(
                initial = existing?.text.orEmpty(),
                saveFailed = saveFailed,
                onSave = { text ->
                    if (repo.saveRule(editingId, text)) {
                        editorOpen = false
                        editingId = null
                        saveFailed = false
                    } else {
                        saveFailed = true
                    }
                },
                onCancel = {
                    editorOpen = false
                    editingId = null
                    saveFailed = false
                },
                onDelete = existing?.let { rule ->
                    {
                        repo.deleteRule(rule.id)
                        editorOpen = false
                        editingId = null
                        saveFailed = false
                    }
                },
            )
        }
    } else {
        LensPrimaryButton(
            text = stringResource(R.string.rules_new),
            onClick = {
                editingId = null
                saveFailed = false
                editorOpen = true
            },
            modifier = Modifier.padding(top = 12.dp, bottom = 8.dp),
        )
    }
    if (state.rules.isEmpty() && !editorOpen) {
        LensEmptyState(
            icon = R.drawable.ic_file,
            title = stringResource(R.string.rules_empty_title),
            body = stringResource(R.string.rules_empty_body),
        )
    }
    state.rules.forEach { rule ->
        RuleRow(
            rule = rule,
            onEdit = {
                editingId = rule.id
                saveFailed = false
                editorOpen = true
            },
            onToggle = { repo.setRuleEnabled(rule.id, it) },
        )
    }
}

@Composable
private fun RuleEditor(
    initial: String,
    saveFailed: Boolean,
    onSave: (String) -> Unit,
    onCancel: () -> Unit,
    onDelete: (() -> Unit)? = null,
) {
    val textState = rememberTextFieldState(initial)
    var confirmDelete by rememberSaveable { mutableStateOf(false) }
    val length = unicodeCharCount(textState.text)
    val tooLong = length > MAX_RULE_CHARS
    LensEditorField(
        state = textState,
        placeholder = stringResource(R.string.rules_placeholder),
        isError = tooLong,
        minHeight = 120.dp,
        counter = stringResource(R.string.prompt_counter, length, MAX_RULE_CHARS),
        fieldDescription = stringResource(R.string.rules_placeholder),
        framed = false,
    )
    if (saveFailed) {
        LensNote(text = stringResource(R.string.library_notice_save_failed), modifier = Modifier.padding(top = 12.dp))
    }
    LensPrimaryButton(
        text = stringResource(R.string.rules_save),
        enabled = textState.text.isNotBlank() && !tooLong,
        onClick = { onSave(textState.text.toString()) },
        modifier = Modifier.padding(top = 12.dp),
    )
    LensSecondaryButton(
        text = stringResource(R.string.action_cancel),
        onClick = onCancel,
        modifier = Modifier.padding(top = 8.dp),
    )
    if (onDelete != null) {
        LensSecondaryButton(
            text = stringResource(R.string.rules_delete),
            onClick = { confirmDelete = true },
            modifier = Modifier.padding(top = 8.dp),
        )
    }
    if (confirmDelete && onDelete != null) {
        AlertDialog(
            onDismissRequest = { confirmDelete = false },
            title = { Text(stringResource(R.string.rules_delete_title)) },
            text = { Text(stringResource(R.string.rules_delete_body)) },
            confirmButton = {
                TextButton(onClick = {
                    confirmDelete = false
                    onDelete()
                }) { Text(stringResource(R.string.rules_delete_confirm)) }
            },
            dismissButton = {
                TextButton(onClick = { confirmDelete = false }) { Text(stringResource(R.string.action_cancel)) }
            },
        )
    }
}

@Composable
private fun RuleRow(rule: Rule, onEdit: () -> Unit, onToggle: (Boolean) -> Unit) {
    LensListRow(
        headline = rule.text,
        supporting = stringResource(if (rule.enabled) R.string.rules_on else R.string.rules_off),
        onClick = onEdit,
        horizontalPadding = 0.dp,
        trailing = {
            Switch(checked = rule.enabled, onCheckedChange = onToggle)
        },
    )
}
