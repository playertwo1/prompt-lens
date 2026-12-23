package io.github.playertwo1.promptlens.ui.library

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.MAX_QUICK_TEXT_CHARS
import io.github.playertwo1.promptlens.core.MAX_RULE_CHARS
import io.github.playertwo1.promptlens.core.Rule
import io.github.playertwo1.promptlens.core.runQuick
import io.github.playertwo1.promptlens.editor.phoneVariables
import io.github.playertwo1.promptlens.library.LibraryRepository
import io.github.playertwo1.promptlens.library.LibraryState
import io.github.playertwo1.promptlens.library.LibraryStatus
import io.github.playertwo1.promptlens.navigation.LensRoutes
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensEditorField
import io.github.playertwo1.promptlens.ui.components.LensEmptyState
import io.github.playertwo1.promptlens.ui.components.LensIconButton
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSegmented
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.editor.LensScreenTitle
import io.github.playertwo1.promptlens.ui.components.previewLine
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import java.time.LocalDateTime

/** Quantidade de atalhos de teclado do Prompts rápidos (slots 1..8). */
private const val SLOT_COUNT = 8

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

/** Início da Biblioteca: Prompts rápidos e Regras são ativos; o restante ainda não existe nesta versão. */
@Composable
fun LibraryHomeContent(state: LibraryState, onOpenPrompts: () -> Unit, onOpenRules: () -> Unit, onOpenSkills: () -> Unit) {
    val colors = LensTheme.colors
    LensScreenTitle(text = stringResource(R.string.area_biblioteca))
    LibraryNotice(state)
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
        leading = { LensTile(icon = R.drawable.ic_nav_folder, tint = colors.accent) },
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
    LensListRow(
        headline = stringResource(R.string.library_profiles_title),
        supporting = stringResource(R.string.library_soon_detail),
        leading = { LensTile(icon = R.drawable.ic_nav_chat, tint = colors.textSecondary) },
        horizontalPadding = 0.dp,
    )
    LensListRow(
        headline = stringResource(R.string.library_mcp_title),
        supporting = stringResource(R.string.library_soon_detail),
        leading = { LensTile(icon = R.drawable.ic_nav_settings, tint = colors.textSecondary) },
        horizontalPadding = 0.dp,
    )
}

/** Lista de prompts rápidos: slots 1..8 primeiro (um toque insere no editor), depois os demais. */
@Composable
fun QuickPromptsContent(state: LibraryState, onOpenPrompt: (String?, Int?) -> Unit) {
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
                        fontSize = 13.sp,
                        fontWeight = FontWeight.Bold,
                        color = if (pinned != null) colors.accent else colors.textSecondary,
                    )
                }
            },
            onClick = { onOpenPrompt(pinned?.id, slot) },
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
            onClick = { onOpenPrompt(prompt.id, null) },
            horizontalPadding = 0.dp,
        )
    }
    LensPrimaryButton(
        text = stringResource(R.string.quick_new),
        onClick = { onOpenPrompt(null, null) },
        modifier = Modifier.padding(top = 12.dp),
    )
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
    val isNew = promptId == LensRoutes.NEW_PROMPT_ID
    val existing = if (isNew) null else state.quick.prompts.firstOrNull { it.id == promptId }
    val titleState = rememberTextFieldState(existing?.title.orEmpty())
    val textState = rememberTextFieldState(existing?.text.orEmpty())
    var slot by rememberSaveable { mutableStateOf(existing?.pinSlot ?: initialSlot ?: 0) }
    var confirmDelete by rememberSaveable { mutableStateOf(false) }
    var saveFailed by rememberSaveable { mutableStateOf(false) }

    if (state.loaded && !isNew && existing == null) {
        LensNote(text = stringResource(R.string.prompt_missing))
        return
    }
    LibraryNotice(state)
    LensSectionTitle(text = stringResource(R.string.prompt_title_label))
    LensEditorField(
        state = titleState,
        placeholder = stringResource(R.string.prompt_title_placeholder),
        minHeight = 56.dp,
        fieldDescription = stringResource(R.string.prompt_title_label),
    )
    LensSectionTitle(text = stringResource(R.string.prompt_text_label), modifier = Modifier.padding(top = 12.dp))
    LensEditorField(
        state = textState,
        placeholder = stringResource(R.string.prompt_text_placeholder),
        minHeight = 200.dp,
        counter = stringResource(R.string.prompt_counter, textState.text.length, MAX_QUICK_TEXT_CHARS),
        fieldDescription = stringResource(R.string.prompt_text_label),
    )
    LensSectionTitle(text = stringResource(R.string.prompt_slot_title), modifier = Modifier.padding(top = 12.dp))
    val slotOptions = listOf(stringResource(R.string.prompt_slot_none)) + (1..SLOT_COUNT).map { it.toString() }
    LensSegmented(
        options = slotOptions,
        selectedIndex = slot,
        onSelect = { slot = it },
    )
    if (saveFailed) {
        LensNote(text = stringResource(R.string.library_notice_save_failed), modifier = Modifier.padding(top = 12.dp))
    }
    LensPrimaryButton(
        text = stringResource(R.string.prompt_save),
        enabled = titleState.text.isNotBlank() && textState.text.isNotBlank(),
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
            onClick = { onInsert(runQuick(existing, phoneVariables(LocalDateTime.now())).text) },
            modifier = Modifier.padding(top = 10.dp),
        )
        LensSecondaryButton(
            text = stringResource(R.string.prompt_delete),
            onClick = { confirmDelete = true },
            modifier = Modifier.padding(top = 10.dp),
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

/** Regras globais: ligar, desligar, editar e excluir. Regras desligadas não entram no envio. */
@Composable
fun RulesContent(repo: LibraryRepository, state: LibraryState) {
    var editorOpen by rememberSaveable { mutableStateOf(false) }
    var editingId by rememberSaveable { mutableStateOf<String?>(null) }
    var saveFailed by rememberSaveable { mutableStateOf(false) }
    LibraryNotice(state)
    LensCaption(text = stringResource(R.string.rules_caption))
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
            icon = R.drawable.ic_nav_folder,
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
            onDelete = { repo.deleteRule(rule.id) },
        )
    }
}

@Composable
private fun RuleEditor(
    initial: String,
    saveFailed: Boolean,
    onSave: (String) -> Unit,
    onCancel: () -> Unit,
) {
    val textState = rememberTextFieldState(initial)
    val length = textState.text.length
    LensEditorField(
        state = textState,
        placeholder = stringResource(R.string.rules_placeholder),
        minHeight = 120.dp,
        counter = stringResource(R.string.prompt_counter, length, MAX_RULE_CHARS),
        fieldDescription = stringResource(R.string.rules_placeholder),
    )
    if (saveFailed) {
        LensNote(text = stringResource(R.string.library_notice_save_failed), modifier = Modifier.padding(top = 12.dp))
    }
    LensPrimaryButton(
        text = stringResource(R.string.rules_save),
        enabled = textState.text.isNotBlank() && length <= MAX_RULE_CHARS,
        onClick = { onSave(textState.text.toString()) },
        modifier = Modifier.padding(top = 12.dp),
    )
    LensSecondaryButton(
        text = stringResource(R.string.action_cancel),
        onClick = onCancel,
        modifier = Modifier.padding(top = 8.dp),
    )
}

@Composable
private fun RuleRow(rule: Rule, onEdit: () -> Unit, onToggle: (Boolean) -> Unit, onDelete: () -> Unit) {
    LensListRow(
        headline = rule.text,
        supporting = stringResource(if (rule.enabled) R.string.rules_on else R.string.rules_off),
        onClick = onEdit,
        horizontalPadding = 0.dp,
        trailing = {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                Switch(checked = rule.enabled, onCheckedChange = onToggle)
                LensIconButton(
                    painter = painterResource(R.drawable.ic_close),
                    contentDescription = stringResource(R.string.rules_delete_cd),
                    onClick = onDelete,
                    tint = LensTheme.colors.textSecondary,
                )
            }
        },
    )
}
