package io.github.playertwo1.promptlens.ui.editor

import android.content.ClipboardManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.SddArtifact
import io.github.playertwo1.promptlens.agent.SddIntent
import io.github.playertwo1.promptlens.agent.recognizeSddCommand
import io.github.playertwo1.promptlens.agent.sddMissingInputs
import io.github.playertwo1.promptlens.core.ClarifyKind
import io.github.playertwo1.promptlens.core.ClarifyQuestion
import io.github.playertwo1.promptlens.core.OptimizationTarget
import io.github.playertwo1.promptlens.core.applyClarifyAnswers
import io.github.playertwo1.promptlens.core.builtInStructures
import io.github.playertwo1.promptlens.core.clarifyQuestions
import io.github.playertwo1.promptlens.editor.AttachOutcome
import io.github.playertwo1.promptlens.editor.Attachment
import io.github.playertwo1.promptlens.editor.AttachmentKind
import io.github.playertwo1.promptlens.editor.AttachmentReader
import io.github.playertwo1.promptlens.editor.ContentResolverAttachmentSource
import io.github.playertwo1.promptlens.editor.EditorMode
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.ImproveState
import io.github.playertwo1.promptlens.editor.MAX_ATTACHMENT_BYTES
import io.github.playertwo1.promptlens.editor.ReadOutcome
import io.github.playertwo1.promptlens.editor.RejectReason
import io.github.playertwo1.promptlens.editor.applyScope
import io.github.playertwo1.promptlens.editor.unresolvedVariables
import io.github.playertwo1.promptlens.skills.BuiltInSkills
import io.github.playertwo1.promptlens.skills.Skill
import io.github.playertwo1.promptlens.skills.SkillDynamicPromptBuilder
import io.github.playertwo1.promptlens.skills.SkillSelectionMode
import io.github.playertwo1.promptlens.swarm.SwarmSelectionMode
import io.github.playertwo1.promptlens.ui.components.IrisMark
import io.github.playertwo1.promptlens.ui.components.IrisOption
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensChip
import io.github.playertwo1.promptlens.ui.components.LensEditorField
import io.github.playertwo1.promptlens.ui.components.LensFilterChip
import io.github.playertwo1.promptlens.ui.components.LensIconButton
import io.github.playertwo1.promptlens.ui.components.LensIrisSelector
import io.github.playertwo1.promptlens.ui.components.LensMotion
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionAction
import io.github.playertwo1.promptlens.ui.components.LensSegmented
import io.github.playertwo1.promptlens.ui.components.rememberSystemReduceMotion
import io.github.playertwo1.promptlens.ui.skills.LocalSkillHost
import io.github.playertwo1.promptlens.ui.skills.skillName
import io.github.playertwo1.promptlens.ui.swarm.LocalSwarmHost
import io.github.playertwo1.promptlens.ui.swarm.titleRes
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.launch
import java.time.LocalDateTime
import java.util.UUID

/** Limite de exibição do contador (caracteres). Não limita o envio: é só a referência visual do campo. */
const val DRAFT_COUNTER_LIMIT = 8_000

private val ATTACHABLE_TYPES = arrayOf("text/*", "application/json", "application/xml")

/**
 * Editor completo: modos, campo, anexos, ações indisponíveis e a melhoria. Reutilizável no balão:
 * depende só de [session] e de lambdas de navegação, nunca de Activity ou ViewModel.
 * Anexos entram por seletor de documentos ou pela área de transferência, sempre por gesto do usuário.
 */
@Composable
fun EditorPanel(
    session: EditorSession,
    compact: Boolean,
    modifier: Modifier = Modifier,
    onOpenModes: () -> Unit = {},
    onOpenAccounts: () -> Unit = {},
    connectFirst: Boolean = true,
) {
    val skillHost = LocalSkillHost.current
    val swarmHost = LocalSwarmHost.current
    val state by session.state.collectAsStateWithLifecycle()
    val source by session.sourceFlow.collectAsStateWithLifecycle()
    val draft = state.draft
    val fieldState: TextFieldState = rememberSessionFieldState(value = draft.text, onChange = session::updateText)
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val reader = remember(context) { AttachmentReader(ContentResolverAttachmentSource(context.contentResolver)) }
    var menuOpen by remember { mutableStateOf(false) }
    var attachmentError by remember { mutableStateOf<Int?>(null) }
    var clarifyText by rememberSaveable { mutableStateOf("") }
    var clarifyQuestions by rememberSaveable(stateSaver = ClarifyQuestionsSaver) {
        mutableStateOf<List<ClarifyQuestion>>(emptyList())
    }
    var clarifyAnswers by rememberSaveable(stateSaver = StringListSaver) {
        mutableStateOf<List<String>>(emptyList())
    }
    var clarifyDismissedFor by rememberSaveable { mutableStateOf<String?>(null) }
    var scopePanelOpen by rememberSaveable { mutableStateOf(false) }
    val localeTag = LocalConfiguration.current.locales[0]?.toLanguageTag() ?: "pt-BR"

    LaunchedEffect(draft.text) {
        if (clarifyQuestions.isNotEmpty() && clarifyText != draft.text) {
            clarifyQuestions = emptyList()
            clarifyAnswers = emptyList()
            clarifyText = ""
        }
        if (clarifyDismissedFor != null && clarifyDismissedFor != draft.text) {
            clarifyDismissedFor = null
        }
        if (scopePanelOpen && draft.text.isBlank()) {
            scopePanelOpen = false
        }
    }

    fun addFromReader(read: suspend () -> ReadOutcome) {
        scope.launch {
            when (val outcome = read()) {
                is ReadOutcome.Ok -> {
                    val result = session.addAttachment(
                        Attachment(UUID.randomUUID().toString(), outcome.name, AttachmentKind.File, outcome.text),
                    )
                    attachmentError = when (result) {
                        AttachOutcome.Added, AttachOutcome.Duplicate -> null
                        AttachOutcome.TotalTooLarge -> R.string.attach_error_total
                    }
                }
                is ReadOutcome.Rejected -> attachmentError = outcome.reason.messageRes()
            }
        }
    }

    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) addFromReader { reader.read(uri.toString()) }
    }

    val modeAuto = stringResource(R.string.mode_auto_short)
    val modeBugFix = stringResource(R.string.mode_bug_fix_short)
    val modeSpec = stringResource(R.string.mode_spec_short)
    val modeRefactor = stringResource(R.string.mode_refactor_short)
    val modeLabels = remember(modeAuto, modeBugFix, modeSpec, modeRefactor) {
        listOf(modeAuto, modeBugFix, modeSpec, modeRefactor)
    }
    val modes = EditorMode.entries
    val targetUserLabel = stringResource(R.string.target_user_prompt)
    val targetSystemLabel = stringResource(R.string.target_system_prompt)
    val targetLabels = remember(targetUserLabel, targetSystemLabel) {
        listOf(targetUserLabel, targetSystemLabel)
    }
    val targets = OptimizationTarget.entries
    val presentation = mapEditorAccountPresentation(
        source = source,
        connectFirst = connectFirst,
    )
    val accountLabel = when (val label = presentation.label) {
        EditorAccountLabel.Simulated -> stringResource(R.string.badge_simulated)
        is EditorAccountLabel.Provider -> label.name
        EditorAccountLabel.None -> stringResource(R.string.account_none)
    }
    val accountColor = if (presentation.label is EditorAccountLabel.Simulated) {
        LensTheme.colors.activity
    } else {
        LensTheme.colors.textSecondary
    }
    val snippetName = stringResource(R.string.paste_snippet_name)
    val missing = remember(draft.text) { unresolvedVariables(draft.text, LocalDateTime.now()) }
    val reduceMotion = rememberSystemReduceMotion()
    val contentSpec = remember(reduceMotion) { LensMotion.contentSizeSpec(reduceMotion) }
    val canImprove = canImproveDraft(
        text = draft.text,
        hasMissingVariables = missing.isNotEmpty(),
        operation = state.operation,
        hasPendingClarify = clarifyQuestions.isNotEmpty(),
        skillSelection = draft.skillSelection,
        swarmSelection = draft.swarmSelection,
    )
    val counter = stringResource(R.string.editor_counter, draft.text.length, "${DRAFT_COUNTER_LIMIT / 1000}k")

    val targetSelector: @Composable () -> Unit = {
        LensSegmented(
            options = targetLabels,
            selectedIndex = targets.indexOf(draft.target),
            onSelect = { session.setOptimizationTarget(targets[it]) },
            modifier = Modifier.testTag("optimization_target_toggle"),
        )
    }

    val canScope = draft.text.isNotBlank() && state.operation !is ImproveState.Running
    val scopeActionCd = stringResource(R.string.scope_action_cd)
    val scopeStateCd = stringResource(
        if (scopePanelOpen) R.string.state_expanded else R.string.state_collapsed,
    )
    val scopeButton: @Composable () -> Unit = {
        Box(
            modifier = Modifier
                .defaultMinSize(minWidth = 48.dp, minHeight = 48.dp)
                .clip(LensTheme.shapes.control)
                .clickable(
                    enabled = canScope,
                    role = Role.Button,
                    onClick = { scopePanelOpen = !scopePanelOpen },
                )
                .semantics {
                    contentDescription = scopeActionCd
                    stateDescription = scopeStateCd
                }
                .padding(horizontal = 8.dp)
                .testTag("scope_open_btn"),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = stringResource(R.string.scope_action),
                style = LensTheme.type.caption,
                color = when {
                    !canScope -> LensTheme.colors.control
                    scopePanelOpen -> LensTheme.colors.accent
                    else -> LensTheme.colors.textSecondary
                },
            )
        }
    }

    Column(
        modifier = modifier.animateContentSize(animationSpec = contentSpec),
        verticalArrangement = Arrangement.spacedBy(if (compact) 10.dp else 12.dp),
    ) {
        targetSelector()
        LensEditorField(
            state = fieldState,
            placeholder = stringResource(R.string.editor_placeholder),
            minHeight = if (compact) 96.dp else 84.dp,
            counter = counter,
            chips = {
                draft.attachments.forEach { attachment ->
                    LensChip(
                        label = attachment.name,
                        onRemove = { session.removeAttachment(attachment.id) },
                        removeContentDescription = stringResource(R.string.remove_attachment_cd, attachment.name),
                    )
                }
            },
            fieldDescription = stringResource(R.string.editor_field_description),
            framed = compact,
            footer = {
                Box {
                    LensIconButton(
                        painter = painterResource(R.drawable.ic_plus),
                        contentDescription = stringResource(R.string.action_add_attachment_cd),
                        onClick = { menuOpen = true },
                    )
                    DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }) {
                        DropdownMenuItem(
                            text = { Text(stringResource(R.string.action_attach_file)) },
                            onClick = {
                                menuOpen = false
                                picker.launch(ATTACHABLE_TYPES)
                            },
                        )
                        DropdownMenuItem(
                            text = { Text(stringResource(R.string.action_paste)) },
                            onClick = {
                                menuOpen = false
                                val clip = context.getSystemService(ClipboardManager::class.java)
                                    ?.primaryClip
                                    ?.takeIf { it.itemCount > 0 }
                                    ?.getItemAt(0)
                                    ?.coerceToText(context)
                                    ?.toString()
                                if (clip.isNullOrBlank()) {
                                    attachmentError = R.string.paste_empty
                                } else {
                                    val size = clip.toByteArray(Charsets.UTF_8).size
                                    if (size > MAX_ATTACHMENT_BYTES) {
                                        attachmentError = R.string.attach_error_too_large
                                    } else {
                                        val outcome = session.addAttachment(
                                            Attachment(
                                                UUID.randomUUID().toString(),
                                                snippetName,
                                                AttachmentKind.Snippet,
                                                clip,
                                            ),
                                        )
                                        attachmentError = if (outcome == AttachOutcome.TotalTooLarge) R.string.attach_error_total else null
                                    }
                                }
                            },
                        )
                    }
                }
                LensIconButton(
                    painter = painterResource(R.drawable.ic_bolt),
                    contentDescription = stringResource(R.string.skill_choose),
                    onClick = { skillHost?.openCatalog?.invoke() },
                    enabled = skillHost != null,
                )
            },
            trailing = {
                scopeButton()
                Box(
                    modifier = Modifier
                        .defaultMinSize(minHeight = 48.dp)
                        .clickable(role = Role.Button, onClick = onOpenAccounts)
                        .padding(horizontal = 8.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = accountLabel,
                        style = LensTheme.type.caption,
                        color = accountColor,
                    )
                }
                LensIconButton(
                    painter = painterResource(R.drawable.ic_nav_settings),
                    contentDescription = stringResource(R.string.action_modes),
                    onClick = onOpenModes,
                    tint = LensTheme.colors.textSecondary,
                )
            },
        )
        sddPreviewLine(
            text = draft.text,
            contextLabels = draft.attachments.map { it.name },
            structureId = draft.structureId,
        )?.let { line ->
            LensCaption(line)
        }
        if (scopePanelOpen && canScope) {
            ScopePreviewPanel(
                draftText = draft.text,
                localeTag = localeTag,
                onApply = { mode ->
                    scopePanelOpen = false
                    session.applyScope(mode, localeTag)
                },
                onOriginal = {
                    scopePanelOpen = false
                    session.applyScope(mode = null)
                },
                onCancel = { scopePanelOpen = false },
            )
        }
        val catalogState = skillHost?.skills?.catalog?.state?.collectAsStateWithLifecycle()?.value
        val availableSkills = remember(catalogState) {
            SkillDynamicPromptBuilder.allPromptSkills(catalogState?.imported.orEmpty())
        }
        if (compact) {
            CompactModeAndDirectivesBar(
                activeMode = draft.mode,
                structureId = draft.structureId,
                modeLabels = modeLabels,
                onSelectMode = session::setMode,
                skillSelection = draft.skillSelection,
                swarmSelection = draft.swarmSelection,
                availableSkills = availableSkills,
                onOpenModes = onOpenModes,
            )
        }
        attachmentError?.let { LensNote(stringResource(it)) }
        if (state.undo != null && state.undo?.acceptedText == draft.text) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                LensCaption(stringResource(R.string.draft_replaced), modifier = Modifier.weight(1f))
                TextButton(onClick = session::undo) {
                    Text(text = stringResource(R.string.action_undo), style = LensTheme.type.caption, color = LensTheme.colors.accent)
                }
            }
        }
        if (missing.isNotEmpty()) {
            LensNote(
                text = stringResource(
                    R.string.variables_blocked,
                    missing.joinToString(separator = ", ") { it.marker },
                ),
                borderColor = LensTheme.colors.approval,
            )
        }
        val clarifyOpen = clarifyQuestions.isNotEmpty() && state.operation !is ImproveState.Running
        if (clarifyOpen) {
            ClarifyPanel(
                questions = clarifyQuestions,
                answers = clarifyAnswers,
                onAnswerChange = { index, updated ->
                    clarifyAnswers = clarifyAnswers.toMutableList().also { list ->
                        if (index in list.indices) list[index] = updated
                    }
                },
                onSubmit = {
                    val pairs = clarifyQuestions.mapIndexed { i, q ->
                        q to clarifyAnswers.getOrElse(i) { "" }
                    }
                    val merged = applyClarifyAnswers(clarifyText, pairs, localeTag)
                    clarifyQuestions = emptyList()
                    clarifyAnswers = emptyList()
                    clarifyText = ""
                    clarifyDismissedFor = merged
                    session.updateText(merged)
                    session.improve()
                },
                onSkip = {
                    val original = clarifyText
                    clarifyQuestions = emptyList()
                    clarifyAnswers = emptyList()
                    clarifyText = ""
                    clarifyDismissedFor = original
                    session.improve()
                },
            )
        }
        val connect = presentation.primaryAction == EditorPrimaryAction.ConnectAccount
        val startImprove = {
            val questions = if (clarifyDismissedFor == draft.text) {
                emptyList()
            } else {
                clarifyQuestions(prompt = draft.text, isContinuation = false, lang = localeTag)
            }
            if (questions.isNotEmpty()) {
                clarifyText = draft.text
                clarifyQuestions = questions
                clarifyAnswers = List(questions.size) { "" }
            } else {
                session.improve()
            }
        }
        if (!clarifyOpen) {
            val label = stringResource(if (connect) R.string.action_connect_account else R.string.action_improve)
            if (compact) {
                LensPrimaryButton(
                    text = label,
                    onClick = if (connect) onOpenAccounts else startImprove,
                    enabled = connect || canImprove,
                    icon = if (connect) R.drawable.ic_user else R.drawable.ic_spark,
                )
            } else {
                ModeDial(
                    labels = modeLabels,
                    descriptions = listOf(
                        stringResource(R.string.mode_auto_desc),
                        stringResource(R.string.mode_bug_fix_desc),
                        stringResource(R.string.mode_spec_desc),
                        stringResource(R.string.mode_refactor_desc),
                    ),
                    selectedIndex = modes.indexOf(draft.mode),
                    onSelect = { session.setMode(modes[it]) },
                    actionLabel = label,
                    onAction = if (connect) onOpenAccounts else startImprove,
                    enabled = connect || canImprove,
                )
            }
        }
        if (!compact) {
            // Os atalhos levam o rascunho junto; sem texto, o Início já mostra as opções de começo.
            val written = draft.text.isNotBlank()
            Column {
                LensSectionAction(
                    title = stringResource(R.string.skills_dynamic_label),
                    action = stringResource(R.string.shortcut_skills),
                    onAction = skillHost?.openCatalog?.takeIf { written },
                )
                EditorSkillSelector(
                    selection = draft.skillSelection,
                    availableSkills = availableSkills,
                    onSelect = session::setSkillSelection,
                )
                LensSectionAction(
                    title = stringResource(R.string.swarm_dynamic_label),
                    action = stringResource(R.string.shortcut_swarm),
                    onAction = swarmHost?.openFromEditor?.takeIf { written },
                )
                EditorSwarmSelector(selection = draft.swarmSelection, onSelect = session::setSwarmSelection)
            }
        }
    }
}

internal val ClarifyQuestionsSaver = listSaver<List<ClarifyQuestion>, String>(
    save = { list -> list.flatMap { listOf(it.kind.name, it.prompt) } },
    restore = { flat ->
        flat.chunked(2).mapNotNull { pair ->
            if (pair.size < 2) return@mapNotNull null
            val kind = ClarifyKind.entries.firstOrNull { it.name == pair[0] } ?: return@mapNotNull null
            ClarifyQuestion(kind = kind, prompt = pair[1])
        }
    },
)

internal val StringListSaver = listSaver<List<String>, String>(
    save = { it },
    restore = { it },
)

@Composable
private fun EditorSkillSelector(
    selection: SkillSelectionMode,
    availableSkills: List<Skill>,
    onSelect: (SkillSelectionMode) -> Unit,
) {
    val reduceMotion = rememberSystemReduceMotion()
    val contentSpec = remember(reduceMotion) { LensMotion.contentSizeSpec(reduceMotion) }
    Column(
        modifier = Modifier.animateContentSize(animationSpec = contentSpec),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        LensIrisSelector(
            options = listOf(
                IrisOption(
                    label = stringResource(R.string.skills_mode_off),
                    mark = IrisMark.Closed,
                    selected = selection is SkillSelectionMode.Off,
                    testTag = "editor_skill_off",
                    onClick = { onSelect(SkillSelectionMode.Off) },
                ),
                IrisOption(
                    label = stringResource(R.string.skills_mode_manual),
                    mark = IrisMark.One,
                    selected = selection is SkillSelectionMode.Manual,
                    testTag = "editor_skill_manual",
                    onClick = {
                        val defaultId = availableSkills.firstOrNull { it.id == BuiltInSkills.REVIEW }?.id
                            ?: availableSkills.firstOrNull()?.id
                            ?: BuiltInSkills.REVIEW
                        onSelect(SkillSelectionMode.Manual(defaultId))
                    },
                ),
                IrisOption(
                    label = stringResource(R.string.skills_mode_combined),
                    mark = IrisMark.Some,
                    selected = selection is SkillSelectionMode.Combined,
                    testTag = "editor_skill_combined",
                    onClick = {
                        val defaults = listOfNotNull(
                            availableSkills.firstOrNull { it.id == BuiltInSkills.REVIEW }?.id,
                        )
                        onSelect(SkillSelectionMode.Combined(defaults))
                    },
                ),
                IrisOption(
                    label = stringResource(R.string.skills_mode_auto),
                    mark = IrisMark.All,
                    selected = selection is SkillSelectionMode.Auto,
                    testTag = "editor_skill_auto",
                    onClick = { onSelect(SkillSelectionMode.Auto) },
                ),
            ),
        )
        when (selection) {
            SkillSelectionMode.Off -> Unit
            SkillSelectionMode.Auto -> LensCaption(stringResource(R.string.skills_dynamic_auto_hint))
            is SkillSelectionMode.Manual -> {
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    availableSkills.forEach { skill ->
                        key(skill.id) {
                            LensFilterChip(
                                label = skillName(skill),
                                selected = selection.skillId == skill.id,
                                onClick = { onSelect(SkillSelectionMode.Manual(skill.id)) },
                            )
                        }
                    }
                }
            }
            is SkillSelectionMode.Combined -> {
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    availableSkills.forEach { skill ->
                        key(skill.id) {
                            val active = skill.id in selection.skillIds
                            LensFilterChip(
                                label = skillName(skill),
                                selected = active,
                                onClick = {
                                    val next = if (active) selection.skillIds - skill.id else selection.skillIds + skill.id
                                    onSelect(SkillSelectionMode.Combined(next))
                                },
                            )
                        }
                    }
                }
                if (selection.skillIds.isEmpty()) {
                    LensCaption(stringResource(R.string.skills_dynamic_pick_one))
                }
            }
        }
    }
}

@Composable
private fun CompactModeAndDirectivesBar(
    activeMode: EditorMode,
    structureId: String?,
    modeLabels: List<String>,
    onSelectMode: (EditorMode) -> Unit,
    skillSelection: SkillSelectionMode,
    swarmSelection: SwarmSelectionMode,
    availableSkills: List<Skill>,
    onOpenModes: () -> Unit,
) {
    var modePickerOpen by rememberSaveable { mutableStateOf(false) }
    val modes = EditorMode.entries
    val activeModeLabel = modeLabels.getOrElse(modes.indexOf(activeMode)) { modeLabels.first() }
    val structureLabel = remember(structureId) {
        structureId?.takeIf { it.isNotBlank() }?.let { id ->
            builtInStructures().firstOrNull { it.id == id }?.label ?: id
        }
    }
    val modeChipLabel = formatCompactModeLabel(activeModeLabel, structureLabel)
    val modeChipCd = stringResource(R.string.compact_mode_chip_cd, modeChipLabel)
    val modeChipState = stringResource(
        if (modePickerOpen) R.string.state_expanded else R.string.state_collapsed,
    )
    val reduceMotion = rememberSystemReduceMotion()
    val contentSpec = remember(reduceMotion) { LensMotion.contentSizeSpec(reduceMotion) }

    Column(
        modifier = Modifier.animateContentSize(animationSpec = contentSpec),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            LensFilterChip(
                label = modeChipLabel,
                selected = true,
                icon = activeMode.iconRes(),
                onClick = { modePickerOpen = !modePickerOpen },
                modifier = Modifier
                    .semantics {
                        contentDescription = modeChipCd
                        stateDescription = modeChipState
                    }
                    .testTag("compact_mode_chip"),
            )
            CompactActiveDirectivesChip(
                skillSelection = skillSelection,
                swarmSelection = swarmSelection,
                availableSkills = availableSkills,
                onOpenModes = onOpenModes,
            )
        }
        if (modePickerOpen) {
            FlowRow(
                modifier = Modifier.testTag("compact_mode_picker"),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                modes.forEachIndexed { index, mode ->
                    LensFilterChip(
                        label = modeLabels[index],
                        selected = mode == activeMode,
                        icon = mode.iconRes(),
                        onClick = {
                            onSelectMode(mode)
                            modePickerOpen = false
                        },
                        modifier = Modifier.testTag("compact_mode_option_${mode.name}"),
                    )
                }
                LensFilterChip(
                    label = stringResource(R.string.compact_mode_more_settings),
                    selected = false,
                    icon = R.drawable.ic_nav_settings,
                    onClick = {
                        modePickerOpen = false
                        onOpenModes()
                    },
                    modifier = Modifier.testTag("compact_mode_open_settings"),
                )
            }
        }
    }
}

/** Formata o rótulo do chip de modo compacto, incluindo a estrutura ativa quando selecionada. */
internal fun formatCompactModeLabel(modeLabel: String, structureLabel: String?): String {
    val cleanStructure = structureLabel?.trim().orEmpty()
    return if (cleanStructure.isEmpty()) modeLabel else "$modeLabel · $cleanStructure"
}

@Composable
private fun CompactActiveDirectivesChip(
    skillSelection: SkillSelectionMode,
    swarmSelection: SwarmSelectionMode,
    availableSkills: List<Skill>,
    onOpenModes: () -> Unit,
) {
    val skillsById = remember(availableSkills) { availableSkills.associateBy { it.id } }
    val skillsLabel = stringResource(R.string.skills_dynamic_label)
    val swarmLabel = stringResource(R.string.swarm_dynamic_label)
    val autoLabel = stringResource(R.string.skills_mode_auto)
    val combinedLabel = stringResource(R.string.skills_mode_combined)
    val skillNames = when (skillSelection) {
        is SkillSelectionMode.Manual -> mapOf(
            skillSelection.skillId to (skillsById[skillSelection.skillId]?.let { skillName(it) } ?: skillSelection.skillId),
        )
        is SkillSelectionMode.Combined -> skillSelection.skillIds.associateWith { id ->
            skillsById[id]?.let { skillName(it) } ?: id
        }
        SkillSelectionMode.Off, SkillSelectionMode.Auto -> emptyMap()
    }
    val swarmNames = when (swarmSelection) {
        is SwarmSelectionMode.Manual -> mapOf(swarmSelection.templateId to stringResource(swarmSelection.templateId.titleRes))
        is SwarmSelectionMode.Combined -> swarmSelection.templateIds.associateWith { stringResource(it.titleRes) }
        SwarmSelectionMode.Off, SwarmSelectionMode.Auto -> emptyMap()
    }
    val summary = formatCompactDirectivesSummary(
        skillSelection = skillSelection,
        swarmSelection = swarmSelection,
        labels = CompactDirectivesLabels(
            skills = skillsLabel,
            swarm = swarmLabel,
            auto = autoLabel,
            combined = combinedLabel,
        ),
        resolveSkillName = { skillNames[it] ?: it },
        resolveSwarmName = { swarmNames[it] ?: it.wireName },
    ) ?: return
    LensFilterChip(
        label = summary,
        selected = true,
        onClick = onOpenModes,
        modifier = Modifier.testTag("compact_directives_summary"),
    )
}

internal data class CompactDirectivesLabels(
    val skills: String,
    val swarm: String,
    val auto: String,
    val combined: String,
)

/** Formata o chip compacto de diretivas ativas para o balão flutuante; retorna null se ambos estiverem Off. */
internal fun formatCompactDirectivesSummary(
    skillSelection: SkillSelectionMode,
    swarmSelection: SwarmSelectionMode,
    labels: CompactDirectivesLabels,
    resolveSkillName: (String) -> String,
    resolveSwarmName: (io.github.playertwo1.promptlens.core.SwarmTemplateId) -> String,
): String? {
    val skillPart = when (skillSelection) {
        SkillSelectionMode.Off -> null
        SkillSelectionMode.Auto -> "${labels.skills}: ${labels.auto}"
        is SkillSelectionMode.Manual -> "${labels.skills}: ${resolveSkillName(skillSelection.skillId)}"
        is SkillSelectionMode.Combined -> {
            val detail = if (skillSelection.skillIds.isEmpty()) {
                labels.combined
            } else {
                skillSelection.skillIds.joinToString(" + ", transform = resolveSkillName)
            }
            "${labels.skills}: $detail"
        }
    }
    val swarmPart = when (swarmSelection) {
        SwarmSelectionMode.Off -> null
        SwarmSelectionMode.Auto -> "${labels.swarm}: ${labels.auto}"
        is SwarmSelectionMode.Manual -> "${labels.swarm}: ${resolveSwarmName(swarmSelection.templateId)}"
        is SwarmSelectionMode.Combined -> {
            val detail = if (swarmSelection.templateIds.isEmpty()) {
                labels.combined
            } else {
                swarmSelection.templateIds.joinToString(" + ", transform = resolveSwarmName)
            }
            "${labels.swarm}: $detail"
        }
    }
    val parts = listOfNotNull(skillPart, swarmPart)
    return if (parts.isEmpty()) null else parts.joinToString(" · ")
}

/** Habilita Melhorar apenas com texto, seleções combinadas válidas, sem variáveis pendentes, sem clarify aberto e sem execução ativa. */
internal fun canImproveDraft(
    text: String,
    hasMissingVariables: Boolean,
    operation: ImproveState,
    hasPendingClarify: Boolean = false,
    skillSelection: SkillSelectionMode = SkillSelectionMode.Off,
    swarmSelection: SwarmSelectionMode = SwarmSelectionMode.Off,
): Boolean {
    val hasEmptyCombinedSkill = skillSelection is SkillSelectionMode.Combined && skillSelection.skillIds.isEmpty()
    val hasEmptyCombinedSwarm = swarmSelection is SwarmSelectionMode.Combined && swarmSelection.templateIds.isEmpty()
    return text.isNotBlank() &&
        !hasMissingVariables &&
        !hasPendingClarify &&
        !hasEmptyCombinedSkill &&
        !hasEmptyCombinedSwarm &&
        operation !is ImproveState.Running
}

/** Mensagem visível para cada motivo de recusa de anexo. */
internal fun RejectReason.messageRes(): Int = when (this) {
    RejectReason.UnsupportedUri -> R.string.attach_error_unsupported
    RejectReason.OwnContent -> R.string.attach_error_own
    RejectReason.TooLarge -> R.string.attach_error_too_large
    RejectReason.Binary -> R.string.attach_error_binary
    RejectReason.PermissionDenied -> R.string.attach_error_permission
    RejectReason.NotFound -> R.string.attach_error_not_found
    RejectReason.ReadFailed -> R.string.attach_error_read
}

@Composable
private fun sddPreviewLine(
    text: String,
    contextLabels: List<String>,
    structureId: String?,
): String? {
    val info = recognizeSddCommand(text) ?: return null
    val goalRes = when (info.intent) {
        SddIntent.Specify -> R.string.sdd_goal_specify
        SddIntent.Clarify -> R.string.sdd_goal_clarify
        SddIntent.Plan -> R.string.sdd_goal_plan
        SddIntent.Tasks -> R.string.sdd_goal_tasks
        SddIntent.Implement -> R.string.sdd_goal_implement
        SddIntent.Analyze -> R.string.sdd_goal_analyze
        SddIntent.Checklist -> R.string.sdd_goal_checklist
        SddIntent.Converge -> R.string.sdd_goal_converge
        SddIntent.OpenSpecProposal -> R.string.sdd_goal_openspec_proposal
        SddIntent.OpenSpecApply -> R.string.sdd_goal_openspec_apply
        SddIntent.Constitution -> R.string.sdd_goal_constitution
    }
    val goal = stringResource(goalRes)
    val missing = sddMissingInputs(info.intent, contextLabels, structureId)
    if (missing.isEmpty()) return goal
    val missingLabels = missing.map { artifact ->
        when (artifact) {
            SddArtifact.Spec -> stringResource(R.string.sdd_artifact_spec)
            SddArtifact.Plan -> stringResource(R.string.sdd_artifact_plan)
            SddArtifact.Tasks -> stringResource(R.string.sdd_artifact_tasks)
        }
    }
    return stringResource(R.string.sdd_missing_inputs, goal, missingLabels.joinToString(", "))
}
