package io.github.playertwo1.promptlens.ui.swarm

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.res.Configuration
import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.MAX_QUICK_TEXT_CHARS
import io.github.playertwo1.promptlens.core.SwarmPromptDraft
import io.github.playertwo1.promptlens.core.SwarmPromptSpec
import io.github.playertwo1.promptlens.core.SwarmTarget
import io.github.playertwo1.promptlens.core.SwarmTemplateGroup
import io.github.playertwo1.promptlens.core.SwarmTemplateId
import io.github.playertwo1.promptlens.core.TeamworkPath
import io.github.playertwo1.promptlens.core.WorkspaceIsolation
import io.github.playertwo1.promptlens.core.allSwarmTemplateSpecs
import io.github.playertwo1.promptlens.core.swarmTemplateSpec
import io.github.playertwo1.promptlens.swarm.SwarmDraft
import io.github.playertwo1.promptlens.swarm.SwarmMode
import io.github.playertwo1.promptlens.ui.components.LARGE_FONT_SCALE
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensChip
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensSegmented
import io.github.playertwo1.promptlens.ui.components.LensTextField
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.components.PartialText
import io.github.playertwo1.promptlens.ui.editor.LensScreenTitle
import io.github.playertwo1.promptlens.ui.project.RowDivider
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import java.util.Locale

/** Resultado visual da ação "Salvar nos Quick Prompts". */
enum class SwarmPromptSaveStatus {
    Idle,
    Saved,
    TooLong,
    Failed,
}

/** Converte um [SwarmDraft] de entrada (Editor/Conversa/Entrevista) em [SwarmPromptDraft]. */
internal fun swarmPromptDraftFrom(
    draft: SwarmDraft,
    selectedTemplate: SwarmTemplateId = defaultTemplateFor(draft.plan.mode),
): SwarmPromptDraft {
    val notes = draft.plan.context.map { it.name to it.text }
    return SwarmPromptDraft(
        template = selectedTemplate,
        goal = draft.plan.goal,
        constraints = draft.plan.criteria.filter { it.isNotBlank() },
        contextNotes = notes,
    )
}

internal fun defaultTemplateFor(mode: SwarmMode): SwarmTemplateId = when (mode) {
    SwarmMode.Parallel -> SwarmTemplateId.SwarmParallelImpl
    SwarmMode.Boost -> SwarmTemplateId.Boost
    SwarmMode.Teamwork -> SwarmTemplateId.Teamwork
    SwarmMode.Debate -> SwarmTemplateId.SwarmInvestigation
}

internal const val MIN_SIDE_BY_SIDE_SECONDARY_BUTTON_WIDTH_DP = 440f

private val SINGLE_LINE_BREAKS = Regex("[\r\n]+")

internal fun promptLangTag(locale: Locale = Locale.getDefault()): String = if (locale.language.lowercase(Locale.ROOT).startsWith("en")) "en" else "pt-BR"

internal fun promptLangTag(configuration: Configuration): String {
    val locale = if (configuration.locales.isEmpty) Locale.getDefault() else configuration.locales[0]
    return promptLangTag(locale)
}

internal fun sanitizeSingleLineInput(text: String): String {
    if ('\n' !in text && '\r' !in text) return text
    return text.replace(SINGLE_LINE_BREAKS, " ")
}

internal fun shouldStackSecondaryActions(availableWidthDp: Float, fontScale: Float): Boolean = fontScale >= LARGE_FONT_SCALE || availableWidthDp < MIN_SIDE_BY_SIDE_SECONDARY_BUTTON_WIDTH_DP

internal fun splitPromptLines(text: String): List<String> = if (text.isEmpty()) emptyList() else text.split('\n')

internal fun evaluateQuickSaveStatus(
    textLength: Int,
    maxChars: Int = MAX_QUICK_TEXT_CHARS,
    saveResult: () -> Boolean,
): SwarmPromptSaveStatus {
    if (textLength > maxChars) return SwarmPromptSaveStatus.TooLong
    return if (saveResult()) SwarmPromptSaveStatus.Saved else SwarmPromptSaveStatus.Failed
}

private const val PENDING_GOAL_CHARS = 60

/** Passo 1 (`ENXAME_MODO`): seleção entre os 7 tipos oficiais de prompt multiagente. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SwarmTemplateSelectorContent(
    selected: SwarmTemplateId,
    projectName: String?,
    contextCount: Int,
    onSelect: (SwarmTemplateId) -> Unit,
    onContinue: () -> Unit,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    parked: List<SwarmPlans.Parked> = emptyList(),
    onResume: (String) -> Unit = {},
) {
    val specs = remember { allSwarmTemplateSpecs() }
    val swarmSpecs = remember(specs) { specs.filter { it.group == SwarmTemplateGroup.Swarm } }
    val multiAgentSpecs = remember(specs) { specs.filter { it.group == SwarmTemplateGroup.MultiAgent } }
    val selectedSpec = swarmTemplateSpec(selected)

    SwarmTemplatePage(onBack, modifier) {
        LensScreenTitle(stringResource(R.string.swarm_tpl_screen_title))
        Text(
            stringResource(R.string.swarm_tpl_screen_subtitle),
            style = LensTheme.type.body,
            color = LensTheme.colors.textSecondary,
            modifier = Modifier.padding(bottom = 12.dp),
        )
        parked.forEach { plan ->
            val goal = plan.prompt?.goal?.trim().orEmpty()
            LensSecondaryButton(
                // O texto de uma conversa privada não aparece fora do próprio plano.
                text = if (plan.draft.isPrivate || goal.isEmpty()) {
                    stringResource(R.string.swarm_pending_private)
                } else {
                    stringResource(R.string.swarm_pending, goal.lineSequence().first().take(PENDING_GOAL_CHARS))
                },
                icon = R.drawable.ic_spark,
                onClick = { onResume(plan.draft.plan.id) },
                modifier = Modifier.padding(bottom = 12.dp).testTag("swarm_pending_${plan.draft.plan.id}"),
            )
        }
        FlowRow(
            modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            LensChip(projectName ?: stringResource(R.string.swarm_plan_no_project), icon = R.drawable.ic_nav_folder)
            LensChip(
                label = if (contextCount == 0) {
                    stringResource(R.string.swarm_plan_no_context)
                } else {
                    stringResource(R.string.swarm_plan_context_count, contextCount)
                },
                icon = R.drawable.ic_nav_settings,
            )
        }

        ModeAdvisorPanel(onUseTemplate = onSelect)

        SwarmFormation(selected.formation, Modifier.padding(top = 12.dp))
        LensSectionTitle(stringResource(R.string.swarm_tpl_group_swarm))
        Column(modifier = Modifier.fillMaxWidth().selectableGroup()) {
            swarmSpecs.forEachIndexed { index, spec ->
                if (index > 0) RowDivider()
                TemplateRow(spec = spec, selected = spec.id == selected, onSelect = { onSelect(spec.id) })
            }
        }

        LensSectionTitle(stringResource(R.string.swarm_tpl_group_multiagent))
        Column(modifier = Modifier.fillMaxWidth().selectableGroup()) {
            multiAgentSpecs.forEachIndexed { index, spec ->
                if (index > 0) RowDivider()
                TemplateRow(spec = spec, selected = spec.id == selected, onSelect = { onSelect(spec.id) })
            }
        }

        LensCard(modifier = Modifier.padding(vertical = 16.dp).testTag("swarm_template_summary")) {
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    stringResource(selectedSpec.id.titleRes),
                    style = LensTheme.type.action,
                    color = LensTheme.colors.text,
                )
                LensChip(selectedSpec.command, icon = R.drawable.ic_code)
                if (selectedSpec.readOnly) {
                    LensChip(stringResource(R.string.swarm_tpl_badge_readonly), icon = R.drawable.ic_eye)
                }
            }
            Text(
                stringResource(selectedSpec.id.whenRes),
                style = LensTheme.type.body,
                color = LensTheme.colors.text,
                modifier = Modifier.padding(top = 8.dp),
            )
            Text(
                stringResource(selectedSpec.id.coordRes),
                style = LensTheme.type.caption,
                color = LensTheme.colors.textSecondary,
                modifier = Modifier.padding(top = 4.dp),
            )
            Text(
                stringResource(selectedSpec.id.verifyRes),
                style = LensTheme.type.caption,
                color = LensTheme.colors.textSecondary,
                modifier = Modifier.padding(top = 4.dp),
            )
        }

        LensPrimaryButton(
            text = stringResource(R.string.swarm_tpl_continue),
            onClick = onContinue,
            icon = R.drawable.ic_arrow_right,
            modifier = Modifier.testTag("swarm_define"),
        )
    }
}

@Composable
private fun TemplateRow(
    spec: SwarmPromptSpec,
    selected: Boolean,
    onSelect: () -> Unit,
) {
    LensListRow(
        // U+2060 impede a quebra de linha entre a barra e o nome do comando.
        headline = "${stringResource(spec.id.titleRes)} (${spec.command.replace("/", "/\u2060")})",
        supporting = stringResource(spec.id.whenRes),
        leading = { LensTile(spec.id.iconRes) },
        trailing = if (selected) ({ LensTile(R.drawable.ic_check, tint = LensTheme.colors.accent) }) else null,
        modifier = Modifier
            .testTag("swarm_mode_${spec.id.wireName}")
            .selectable(selected = selected, role = Role.RadioButton, onClick = onSelect),
        horizontalPadding = 0.dp,
    )
}

/** Passo 2 (`ENXAME_PLANO`): pedido, modo e detalhes opcionais que a IA transforma em um prompt editável. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SwarmPromptBuilderContent(
    draft: SwarmPromptDraft,
    leftOut: List<String>,
    saveStatus: SwarmPromptSaveStatus,
    onEdit: ((SwarmPromptDraft) -> SwarmPromptDraft) -> Unit,
    onGenerate: () -> Unit,
    onOpenInEditor: (String) -> Unit,
    onSaveQuickPrompt: (String, String) -> Unit,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    state: SwarmDynamicState = remember { SwarmDynamicState() },
    onCancel: () -> Unit = {},
    partial: String = "",
) {
    val focusManager = LocalFocusManager.current
    val moveNext = remember(focusManager) {
        KeyboardActions(onNext = { focusManager.moveFocus(FocusDirection.Next) })
    }
    val templates = state.templates(draft.template)
    val specs = templates.map(::swarmTemplateSpec)

    SwarmTemplatePage(onBack, modifier) {
        LensScreenTitle(stringResource(R.string.swarm_tpl_builder_title))
        LensNote(
            stringResource(R.string.swarm_tpl_builder_note),
            modifier = Modifier.padding(bottom = 12.dp),
            borderColor = LensTheme.colors.accent,
        )
        if (leftOut.isNotEmpty()) {
            LensNote(
                stringResource(R.string.swarm_plan_left_out, leftOut.joinToString(", ")),
                modifier = Modifier.padding(bottom = 12.dp),
                borderColor = LensTheme.colors.approval,
            )
        }

        SwarmModeSelector(state = state, template = draft.template, onTemplate = { id -> onEdit { it.copy(template = id) } })

        LensSectionTitle(stringResource(R.string.swarm_tpl_target_label))
        LensSegmented(
            options = SwarmTarget.entries.map { stringResource(it.labelRes) },
            selectedIndex = draft.target.ordinal,
            onSelect = { index -> onEdit { it.copy(target = SwarmTarget.entries[index]) } },
            wrap = true,
            optionTags = SwarmTarget.entries.map { "swarm_target_${it.wireName}" },
            modifier = Modifier.padding(bottom = 12.dp),
        )

        PromptField(
            value = draft.goal,
            onChange = { goal -> onEdit { it.copy(goal = goal) } },
            label = stringResource(R.string.swarm_tpl_field_goal),
            hint = stringResource(R.string.swarm_tpl_field_goal_hint),
            minLines = 3,
            modifier = Modifier.testTag("swarm_goal"),
        )

        PromptField(
            value = draft.slices.joinToString("\n") { it.owns },
            onChange = { text -> onEdit { d -> d.copy(slices = mergeSlices(d.slices, sliceLines(d.slices, text))) } },
            label = stringResource(R.string.swarm_tpl_field_slices),
            hint = stringResource((templates.singleOrNull() ?: SwarmTemplateId.SwarmParallelImpl).slicesHintRes),
            minLines = 2,
            modifier = Modifier.testTag("swarm_slices"),
        )
        SliceWarningNotes(draft.slices)
        if (templates.isEmpty() || templates.any { it.hasWorkerContract }) {
            WorkerContractRows(draft.slices) { index, slice ->
                onEdit { d -> d.copy(slices = d.slices.mapIndexed { i, old -> if (i == index) slice else old }) }
            }
        }

        val isAntigravity = draft.target == SwarmTarget.Antigravity

        if (isAntigravity && specs.any { it.supportsWorkspaceIsolation }) {
            LensSectionTitle(stringResource(R.string.swarm_tpl_workspace_label))
            Column(modifier = Modifier.fillMaxWidth().selectableGroup()) {
                WorkspaceIsolation.entries.forEach { isolation ->
                    LensListRow(
                        headline = stringResource(isolation.labelRes),
                        trailing = if (draft.workspaceIsolation == isolation) ({ LensTile(R.drawable.ic_check, tint = LensTheme.colors.accent) }) else null,
                        modifier = Modifier
                            .testTag("swarm_workspace_${isolation.name.lowercase(Locale.ROOT)}")
                            .selectable(
                                selected = draft.workspaceIsolation == isolation,
                                role = Role.RadioButton,
                                onClick = { onEdit { it.copy(workspaceIsolation = isolation) } },
                            ),
                        horizontalPadding = 0.dp,
                    )
                }
            }
        }

        if (isAntigravity && specs.any { it.supportsVerifierModel }) {
            PromptField(
                value = draft.verifierModel,
                onChange = { model -> onEdit { it.copy(verifierModel = model) } },
                label = stringResource(R.string.swarm_tpl_verifier_model_label),
                hint = stringResource(R.string.swarm_tpl_verifier_model_hint),
                singleLine = true,
                imeAction = ImeAction.Next,
                keyboardActions = moveNext,
                modifier = Modifier.padding(top = 8.dp).testTag("swarm_verifier_model"),
            )
        }

        if (isAntigravity && templates.any { it == SwarmTemplateId.Boost || it == SwarmTemplateId.Teamwork }) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(vertical = 4.dp)
                    .toggleable(
                        value = draft.leanMode,
                        role = Role.Switch,
                        onValueChange = { enabled -> onEdit { it.copy(leanMode = enabled) } },
                    )
                    .testTag("swarm_lean_mode"),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    stringResource(R.string.swarm_tpl_lean_mode),
                    style = LensTheme.type.body,
                    color = LensTheme.colors.text,
                    modifier = Modifier.weight(1f).padding(end = 12.dp),
                )
                Switch(
                    checked = draft.leanMode,
                    onCheckedChange = null,
                )
            }
        }

        if (isAntigravity && specs.any { it.supportsTeamworkPath }) {
            LensSectionTitle(stringResource(R.string.swarm_tpl_teamwork_path_label))
            Column(modifier = Modifier.fillMaxWidth().selectableGroup()) {
                TeamworkPath.entries.forEach { path ->
                    LensListRow(
                        headline = stringResource(path.labelRes),
                        trailing = if (draft.teamworkPath == path) ({ LensTile(R.drawable.ic_check, tint = LensTheme.colors.accent) }) else null,
                        modifier = Modifier
                            .testTag("swarm_teamwork_path_${path.name.lowercase(Locale.ROOT)}")
                            .selectable(
                                selected = draft.teamworkPath == path,
                                role = Role.RadioButton,
                                onClick = { onEdit { it.copy(teamworkPath = path) } },
                            ),
                        horizontalPadding = 0.dp,
                    )
                }
            }
            LensSectionTitle(stringResource(R.string.swarm_tpl_teamwork_scope_title))
            PromptField(
                value = draft.teamworkDone,
                onChange = { v -> onEdit { it.copy(teamworkDone = v) } },
                label = stringResource(R.string.swarm_tpl_teamwork_done),
                singleLine = true,
                imeAction = ImeAction.Next,
                keyboardActions = moveNext,
                modifier = Modifier.testTag("swarm_teamwork_done"),
            )
            PromptField(
                value = draft.teamworkKeep,
                onChange = { v -> onEdit { it.copy(teamworkKeep = v) } },
                label = stringResource(R.string.swarm_tpl_teamwork_keep),
                singleLine = true,
                imeAction = ImeAction.Next,
                keyboardActions = moveNext,
                modifier = Modifier.testTag("swarm_teamwork_keep"),
            )
            PromptField(
                value = draft.teamworkCheck,
                onChange = { v -> onEdit { it.copy(teamworkCheck = v) } },
                label = stringResource(R.string.swarm_tpl_teamwork_check),
                singleLine = true,
                imeAction = ImeAction.Next,
                keyboardActions = moveNext,
                modifier = Modifier.testTag("swarm_teamwork_check"),
            )
        }

        if (isAntigravity && templates == listOf(SwarmTemplateId.Subagents)) {
            PromptField(
                value = draft.subagentTarget,
                onChange = { target -> onEdit { it.copy(subagentTarget = target) } },
                label = stringResource(R.string.swarm_tpl_subagent_target_label),
                hint = stringResource(R.string.swarm_tpl_subagent_target_hint),
                singleLine = true,
                capitalization = KeyboardCapitalization.None,
                imeAction = ImeAction.Next,
                keyboardActions = moveNext,
                modifier = Modifier.testTag("swarm_subagent_target"),
            )
        }

        PromptField(
            value = draft.constraints.joinToString("\n"),
            onChange = { text -> onEdit { it.copy(constraints = splitPromptLines(text)) } },
            label = stringResource(R.string.swarm_tpl_field_constraints),
            hint = stringResource(R.string.swarm_tpl_field_constraints_hint),
            minLines = 2,
            modifier = Modifier.testTag("swarm_constraints"),
        )

        PromptField(
            value = draft.verification,
            onChange = { v -> onEdit { it.copy(verification = v) } },
            label = stringResource(R.string.swarm_tpl_field_verification),
            hint = stringResource(R.string.swarm_tpl_field_verification_hint),
            minLines = 2,
            modifier = Modifier.testTag("swarm_verification"),
        )

        PromptField(
            value = state.adjustment,
            onChange = { state.adjustment = it },
            label = stringResource(R.string.skills_dynamic_adjustment_label),
            modifier = Modifier.testTag("swarm_adjustment"),
        )
        LensPrimaryButton(
            text = stringResource(
                when {
                    state.generating -> R.string.skills_dynamic_generating
                    state.generated != null -> R.string.skills_dynamic_redo
                    else -> R.string.skills_dynamic_generate_ai
                },
            ),
            icon = R.drawable.ic_spark,
            enabled = state.canGenerate(draft.goal),
            onClick = onGenerate,
            modifier = Modifier.testTag("swarm_enhance_ai"),
        )
        if (state.generating) {
            LensSecondaryButton(
                text = stringResource(R.string.action_cancel),
                onClick = onCancel,
                modifier = Modifier.testTag("swarm_enhance_cancel"),
            )
            if (partial.isNotBlank()) PartialText(partial)
        }
        state.failure?.let { SwarmFailureNote(it, enabled = state.canGenerate(draft.goal), onRetry = onGenerate) }
        state.generated?.let { generated ->
            GeneratedPromptSection(
                generated = generated,
                state = state,
                goal = draft.goal,
                saveStatus = saveStatus,
                onOpenInEditor = onOpenInEditor,
                onSaveQuickPrompt = onSaveQuickPrompt,
            )
        }
    }
}

/** Resultado da IA: modelos, motivo, avisos e o Markdown editável com as ações. */
@Composable
private fun GeneratedPromptSection(
    generated: SwarmGenerated,
    state: SwarmDynamicState,
    goal: String,
    saveStatus: SwarmPromptSaveStatus,
    onOpenInEditor: (String) -> Unit,
    onSaveQuickPrompt: (String, String) -> Unit,
) {
    val context = LocalContext.current
    val fontScale = LocalConfiguration.current.fontScale
    val prompt = state.markdown
    var copied by remember(prompt) { mutableStateOf(false) }

    Column(modifier = Modifier.fillMaxWidth().padding(top = 12.dp)) {
        SwarmGeneratedSummary(generated)
        PromptField(
            value = prompt,
            onChange = { state.markdown = it },
            label = stringResource(R.string.skills_dynamic_result_label),
            minLines = 6,
            modifier = Modifier.testTag("swarm_prompt_preview"),
        )
        Text(
            text = stringResource(R.string.prompt_counter, prompt.length, MAX_QUICK_TEXT_CHARS),
            style = LensTheme.type.caption,
            fontWeight = FontWeight.SemiBold,
            color = if (prompt.length > MAX_QUICK_TEXT_CHARS) LensTheme.colors.error else LensTheme.colors.textSecondary,
            textAlign = TextAlign.End,
            modifier = Modifier.fillMaxWidth().padding(bottom = 12.dp).testTag("swarm_prompt_counter"),
        )
        if (copied) {
            LensNote(
                stringResource(R.string.swarm_tpl_action_copied),
                modifier = Modifier.padding(bottom = 8.dp).testTag("swarm_copied_note"),
                borderColor = LensTheme.colors.accent,
            )
        }
        SaveStatusNote(saveStatus)
        LensPrimaryButton(
            text = stringResource(R.string.swarm_tpl_action_copy),
            icon = R.drawable.ic_copy,
            enabled = prompt.isNotBlank(),
            onClick = {
                copyToClipboard(context, prompt)
                copied = true
            },
            modifier = Modifier.testTag("swarm_copy_prompt"),
        )
        BoxWithConstraints(modifier = Modifier.fillMaxWidth().padding(top = 8.dp)) {
            val editor: @Composable (Modifier) -> Unit = { own ->
                LensSecondaryButton(
                    text = stringResource(R.string.swarm_tpl_action_editor),
                    enabled = prompt.isNotBlank(),
                    onClick = { onOpenInEditor(prompt) },
                    modifier = own.testTag("swarm_open_editor"),
                )
            }
            val save: @Composable (Modifier) -> Unit = { own ->
                LensSecondaryButton(
                    text = stringResource(R.string.swarm_tpl_action_save),
                    enabled = prompt.isNotBlank(),
                    onClick = { onSaveQuickPrompt(goal.trim(), prompt) },
                    modifier = own.testTag("swarm_save_prompt"),
                )
            }
            if (shouldStackSecondaryActions(maxWidth.value, fontScale)) {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    editor(Modifier)
                    save(Modifier)
                }
            } else {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    editor(Modifier.weight(1f))
                    save(Modifier.weight(1f))
                }
            }
        }
    }
}

@Composable
private fun SaveStatusNote(status: SwarmPromptSaveStatus) {
    val message = when (status) {
        SwarmPromptSaveStatus.Idle -> return
        SwarmPromptSaveStatus.Saved -> R.string.swarm_tpl_action_saved
        SwarmPromptSaveStatus.TooLong -> R.string.swarm_tpl_action_save_too_long
        SwarmPromptSaveStatus.Failed -> R.string.swarm_tpl_action_save_failed
    }
    val saved = status == SwarmPromptSaveStatus.Saved
    LensNote(
        stringResource(message),
        modifier = Modifier.padding(bottom = 8.dp).testTag(if (saved) "swarm_saved_note" else "swarm_save_error"),
        borderColor = if (saved) LensTheme.colors.accent else LensTheme.colors.error,
    )
}

private fun copyToClipboard(context: Context, text: String) {
    val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return
    cm.setPrimaryClip(ClipData.newPlainText("PromptLens Swarm Prompt", text))
}

@Composable
private fun SwarmTemplatePage(
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    BackHandler(onBack = onBack)
    BoxWithConstraints(modifier) {
        val own = if (constraints.hasBoundedHeight) {
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).imePadding()
                .padding(start = 20.dp, end = 20.dp, bottom = 16.dp)
        } else {
            Modifier.fillMaxWidth()
        }
        Column(modifier = own, content = content)
    }
}

@Composable
internal fun PromptField(
    value: String,
    onChange: (String) -> Unit,
    label: String,
    modifier: Modifier = Modifier,
    hint: String? = null,
    minLines: Int = 1,
    singleLine: Boolean = false,
    capitalization: KeyboardCapitalization = KeyboardCapitalization.Sentences,
    imeAction: ImeAction = ImeAction.Default,
    keyboardActions: KeyboardActions = KeyboardActions.Default,
) {
    LensTextField(
        value = value,
        onValueChange = { next ->
            onChange(if (singleLine) sanitizeSingleLineInput(next) else next)
        },
        modifier = modifier.padding(bottom = 8.dp),
        label = label,
        placeholder = hint,
        singleLine = singleLine,
        minLines = if (singleLine) 1 else minLines,
        keyboardOptions = KeyboardOptions(
            capitalization = capitalization,
            imeAction = imeAction,
        ),
        keyboardActions = keyboardActions,
    )
}

@get:StringRes
internal val SwarmTemplateId.titleRes: Int
    get() = when (this) {
        SwarmTemplateId.SwarmParallelImpl -> R.string.swarm_tpl_parallel_title
        SwarmTemplateId.SwarmCrossModel -> R.string.swarm_tpl_cross_model_title
        SwarmTemplateId.SwarmInvestigation -> R.string.swarm_tpl_investigation_title
        SwarmTemplateId.SwarmTestRepair -> R.string.swarm_tpl_test_repair_title
        SwarmTemplateId.Boost -> R.string.swarm_tpl_boost_title
        SwarmTemplateId.Teamwork -> R.string.swarm_tpl_teamwork_title
        SwarmTemplateId.Subagents -> R.string.swarm_tpl_subagents_title
    }

@get:StringRes
private val SwarmTemplateId.whenRes: Int
    get() = when (this) {
        SwarmTemplateId.SwarmParallelImpl -> R.string.swarm_tpl_parallel_when
        SwarmTemplateId.SwarmCrossModel -> R.string.swarm_tpl_cross_model_when
        SwarmTemplateId.SwarmInvestigation -> R.string.swarm_tpl_investigation_when
        SwarmTemplateId.SwarmTestRepair -> R.string.swarm_tpl_test_repair_when
        SwarmTemplateId.Boost -> R.string.swarm_tpl_boost_when
        SwarmTemplateId.Teamwork -> R.string.swarm_tpl_teamwork_when
        SwarmTemplateId.Subagents -> R.string.swarm_tpl_subagents_when
    }

@get:StringRes
private val SwarmTemplateId.coordRes: Int
    get() = when (this) {
        SwarmTemplateId.SwarmParallelImpl -> R.string.swarm_tpl_parallel_coord
        SwarmTemplateId.SwarmCrossModel -> R.string.swarm_tpl_cross_model_coord
        SwarmTemplateId.SwarmInvestigation -> R.string.swarm_tpl_investigation_coord
        SwarmTemplateId.SwarmTestRepair -> R.string.swarm_tpl_test_repair_coord
        SwarmTemplateId.Boost -> R.string.swarm_tpl_boost_coord
        SwarmTemplateId.Teamwork -> R.string.swarm_tpl_teamwork_coord
        SwarmTemplateId.Subagents -> R.string.swarm_tpl_subagents_coord
    }

@get:StringRes
private val SwarmTemplateId.verifyRes: Int
    get() = when (this) {
        SwarmTemplateId.SwarmParallelImpl -> R.string.swarm_tpl_parallel_verify
        SwarmTemplateId.SwarmCrossModel -> R.string.swarm_tpl_cross_model_verify
        SwarmTemplateId.SwarmInvestigation -> R.string.swarm_tpl_investigation_verify
        SwarmTemplateId.SwarmTestRepair -> R.string.swarm_tpl_test_repair_verify
        SwarmTemplateId.Boost -> R.string.swarm_tpl_boost_verify
        SwarmTemplateId.Teamwork -> R.string.swarm_tpl_teamwork_verify
        SwarmTemplateId.Subagents -> R.string.swarm_tpl_subagents_verify
    }

@get:DrawableRes
internal val SwarmTemplateId.iconRes: Int
    get() = when (this) {
        SwarmTemplateId.SwarmParallelImpl -> R.drawable.ic_grid
        SwarmTemplateId.SwarmCrossModel -> R.drawable.ic_code
        SwarmTemplateId.SwarmInvestigation -> R.drawable.ic_search
        SwarmTemplateId.SwarmTestRepair -> R.drawable.ic_check
        SwarmTemplateId.Boost -> R.drawable.ic_bolt
        SwarmTemplateId.Teamwork -> R.drawable.ic_branch
        SwarmTemplateId.Subagents -> R.drawable.ic_spark
    }

@get:StringRes
private val SwarmTemplateId.slicesHintRes: Int
    get() = when (this) {
        SwarmTemplateId.SwarmParallelImpl, SwarmTemplateId.SwarmCrossModel -> R.string.swarm_tpl_field_slices_parallel_hint
        SwarmTemplateId.SwarmInvestigation -> R.string.swarm_tpl_field_slices_investigation_hint
        SwarmTemplateId.SwarmTestRepair -> R.string.swarm_tpl_field_slices_test_hint
        SwarmTemplateId.Boost -> R.string.swarm_tpl_field_slices_parallel_hint
        SwarmTemplateId.Teamwork -> R.string.swarm_tpl_field_slices_teamwork_hint
        SwarmTemplateId.Subagents -> R.string.swarm_tpl_field_slices_subagents_hint
    }

@get:StringRes
private val SwarmTarget.labelRes: Int
    get() = when (this) {
        SwarmTarget.Antigravity -> R.string.swarm_tpl_target_antigravity
        SwarmTarget.CodexSubagents -> R.string.swarm_tpl_target_codex_subagents
        SwarmTarget.ClaudeSubagents -> R.string.swarm_tpl_target_claude_subagents
        SwarmTarget.ClaudeAgentTeams -> R.string.swarm_tpl_target_claude_agent_teams
    }

@get:StringRes
private val WorkspaceIsolation.labelRes: Int
    get() = when (this) {
        WorkspaceIsolation.Shared -> R.string.swarm_tpl_workspace_shared
        WorkspaceIsolation.PerWorkerCopy -> R.string.swarm_tpl_workspace_copy
    }

@get:StringRes
private val TeamworkPath.labelRes: Int
    get() = when (this) {
        TeamworkPath.DistributedCoding -> R.string.swarm_tpl_path_distributed
        TeamworkPath.IterativeCoding -> R.string.swarm_tpl_path_iterative
        TeamworkPath.DocumentReview -> R.string.swarm_tpl_path_document
        TeamworkPath.MathProof -> R.string.swarm_tpl_path_math
    }
