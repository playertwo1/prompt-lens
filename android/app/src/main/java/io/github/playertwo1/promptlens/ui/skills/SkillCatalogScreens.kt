package io.github.playertwo1.promptlens.ui.skills

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AgentUseCases
import io.github.playertwo1.promptlens.agent.BackgroundGeneration
import io.github.playertwo1.promptlens.agent.SendOutcome
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.editor.PromptEnvelopeSupport
import io.github.playertwo1.promptlens.skills.BuiltInSkills
import io.github.playertwo1.promptlens.skills.Skill
import io.github.playertwo1.promptlens.skills.SkillBlock
import io.github.playertwo1.promptlens.skills.SkillCapability
import io.github.playertwo1.promptlens.skills.SkillCatalog
import io.github.playertwo1.promptlens.skills.SkillCatalogStatus
import io.github.playertwo1.promptlens.skills.SkillDynamicPromptBuilder
import io.github.playertwo1.promptlens.skills.SkillEnhanceOutput
import io.github.playertwo1.promptlens.skills.SkillEnhanceResult
import io.github.playertwo1.promptlens.skills.SkillGroup
import io.github.playertwo1.promptlens.skills.SkillImportResult
import io.github.playertwo1.promptlens.skills.SkillOrigin
import io.github.playertwo1.promptlens.skills.SkillPreview
import io.github.playertwo1.promptlens.skills.SkillPromptEnhancer
import io.github.playertwo1.promptlens.skills.SkillProvenance
import io.github.playertwo1.promptlens.skills.SkillSelectionMode
import io.github.playertwo1.promptlens.skills.SkillSessions
import io.github.playertwo1.promptlens.ui.agent.sendFailureNotice
import io.github.playertwo1.promptlens.ui.components.IrisMark
import io.github.playertwo1.promptlens.ui.components.IrisOption
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensEmptyState
import io.github.playertwo1.promptlens.ui.components.LensFilterChip
import io.github.playertwo1.promptlens.ui.components.LensIrisSelector
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensSegmented
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.components.PartialText
import io.github.playertwo1.promptlens.ui.editor.LensScreenTitle
import io.github.playertwo1.promptlens.ui.swarm.shouldStackSecondaryActions
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.IOException

/** Limite de segurança para leitura de arquivo de skill (1 MiB); textos longos são condensados no envio. */
private const val MAX_IMPORT_BYTES = 1024 * 1024
private val IMPORT_TYPES = arrayOf("text/*", "application/octet-stream")

private enum class CatalogTab(@StringRes val labelRes: Int) {
    App(R.string.skills_filter_app),
    Mine(R.string.skills_filter_mine),
    Generate(R.string.skills_filter_generate),
}

/** Catálogo (A03): skills do aplicativo, as da pessoa e o gerador dinâmico com IA. */
@Composable
fun SkillCatalogContent(
    catalog: SkillCatalog,
    onOpenSkill: (String) -> Unit,
    enhancer: SkillPromptEnhancer? = null,
    generation: BackgroundGeneration<SkillEnhanceResult>? = null,
    initialDraft: String = "",
    onUseInEditor: (String) -> Unit = {},
    memory: SkillGeneratorMemory = remember { SkillGeneratorMemory() },
) {
    val state by catalog.state.collectAsStateWithLifecycle()
    // Reaberta com uma geração pendente, a tela volta direto para onde o resultado aparece.
    var tab by rememberSaveable {
        mutableStateOf(if (!generation?.state?.value.isNullOrEmpty()) CatalogTab.Generate else CatalogTab.App)
    }
    var preview by remember { mutableStateOf<SkillPreview?>(null) }
    var notice by remember { mutableIntStateOf(0) }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            val file = withContext(Dispatchers.IO) { readSkillFile(context, uri) }
            notice = 0
            when (val result = file?.let { catalog.preview(it.second, it.first) }) {
                null -> notice = R.string.skill_import_unreadable
                SkillImportResult.Empty -> notice = R.string.skill_import_empty
                SkillImportResult.ReservedName -> notice = R.string.skill_import_reserved
                is SkillImportResult.Preview -> preview = result.preview
            }
        }
    }
    preview?.let { current ->
        SkillImportPreview(
            preview = current,
            onInstall = {
                scope.launch {
                    if (catalog.install(current)) {
                        preview = null
                        tab = CatalogTab.Mine
                    } else {
                        preview = null
                        notice = R.string.skill_save_failed
                    }
                }
            },
            onCancel = { preview = null },
        )
        return
    }

    LensScreenTitle(text = stringResource(R.string.library_skills_title))
    val tabs = CatalogTab.entries.filter { it != CatalogTab.Generate || (enhancer != null && generation != null) }
    LensSegmented(
        options = tabs.map { stringResource(it.labelRes) },
        selectedIndex = tabs.indexOf(tab),
        onSelect = { tab = tabs[it] },
    )
    val statusText = when (state.status) {
        SkillCatalogStatus.Recovered -> R.string.skills_recovered
        SkillCatalogStatus.NewerVersion -> R.string.skills_newer
        SkillCatalogStatus.ReadFailed -> R.string.skills_read_failed
        SkillCatalogStatus.SaveFailed -> R.string.skill_save_failed
        SkillCatalogStatus.Loading, SkillCatalogStatus.Ready -> 0
    }
    if (statusText != 0) {
        LensNote(text = stringResource(statusText), modifier = Modifier.padding(top = 12.dp), borderColor = LensTheme.colors.approval)
    }
    if (notice != 0 && notice != statusText) {
        LensNote(text = stringResource(notice), modifier = Modifier.padding(top = 12.dp), borderColor = LensTheme.colors.error)
    }
    when (tab) {
        CatalogTab.App -> {
            SkillGroupRows(stringResource(R.string.skills_group_discovery), BuiltInSkills.all.filter { it.group == SkillGroup.Discovery }, onOpenSkill)
            SkillGroupRows(stringResource(R.string.skills_group_production), BuiltInSkills.all.filter { it.group == SkillGroup.Production }, onOpenSkill)
        }
        CatalogTab.Mine -> {
            if (state.imported.isEmpty()) {
                LensEmptyState(
                    icon = R.drawable.ic_file,
                    title = stringResource(R.string.skills_mine_empty_title),
                    body = stringResource(R.string.skills_mine_empty_body),
                )
            } else {
                Spacer(Modifier.height(8.dp))
                state.imported.forEach { skill -> SkillRow(skill, onClick = { onOpenSkill(skill.id) }) }
            }
        }
        CatalogTab.Generate -> {
            if (enhancer != null && generation != null) {
                SkillDynamicGeneratorSection(
                    skills = SkillDynamicPromptBuilder.allPromptSkills(state.imported),
                    enhancer = enhancer,
                    generation = generation,
                    memory = memory,
                    initialDraft = initialDraft,
                    onUseInEditor = onUseInEditor,
                )
            }
        }
    }
    if (tab != CatalogTab.Generate) {
        Spacer(Modifier.height(20.dp))
        LensSecondaryButton(
            text = stringResource(R.string.skills_import),
            icon = R.drawable.ic_plus,
            enabled = state.writable,
            onClick = {
                try {
                    picker.launch(IMPORT_TYPES)
                } catch (missing: android.content.ActivityNotFoundException) {
                    notice = R.string.conversa_attach_picker_unavailable
                }
            },
        )
    }
}

/** Uma geração de Skills por vez: a tela só tem um gerador. */
private const val SKILLS_KEY = "skills"

/** Formulário do gerador guardado enquanto o app vive. Os textos valem para o rascunho do editor que os originou. */
class SkillGeneratorMemory {
    internal var form: SkillGeneratorForm? = null
}

internal data class SkillGeneratorForm(
    val modeKind: DynamicModeKind,
    val manualId: String,
    val combinedIds: List<String>,
    val initialDraft: String,
    val request: String,
    val adjustment: String,
    val output: SkillGeneratedOutput?,
    val markdown: String,
    val errorRes: Int,
)

internal enum class DynamicModeKind(@StringRes val labelRes: Int, val mark: IrisMark) {
    Manual(R.string.skills_mode_manual, IrisMark.One),
    Combined(R.string.skills_mode_combined, IrisMark.Some),
    Auto(R.string.skills_mode_auto, IrisMark.All),
}

private const val SAVED_OUTPUT_FIELD_COUNT = 3

/** Resumo persistível do resultado da geração dinâmica de Skills (sobrevive à rotação). */
internal data class SkillGeneratedOutput(
    val appliedSkillIds: List<String>,
    val rationale: String,
    val warnings: List<String>,
    val provenance: SkillProvenance? = null,
    val hasSelectionHeader: Boolean = false,
) {
    companion object {
        fun from(output: SkillEnhanceOutput): SkillGeneratedOutput = SkillGeneratedOutput(
            appliedSkillIds = output.appliedSkillIds,
            rationale = output.rationale,
            warnings = output.warnings,
            provenance = output.provenance,
            hasSelectionHeader = output.hasSelectionHeader,
        )

        fun saver(): Saver<SkillGeneratedOutput?, Any> = Saver(
            save = { current ->
                if (current == null) {
                    false
                } else {
                    arrayListOf<Any>(
                        ArrayList(current.appliedSkillIds),
                        current.rationale,
                        ArrayList(current.warnings),
                        current.provenance?.wireName.orEmpty(),
                        current.hasSelectionHeader,
                    )
                }
            },
            restore = { saved ->
                val fields = saved as? List<*> ?: return@Saver null
                if (fields.size < SAVED_OUTPUT_FIELD_COUNT) return@Saver null
                val applied = (fields[0] as? List<*>)?.mapNotNull { it as? String } ?: emptyList()
                val rationale = fields[1] as? String ?: ""
                val warnings = (fields[2] as? List<*>)?.mapNotNull { it as? String } ?: emptyList()
                val provenanceWire = fields.getOrNull(3) as? String
                val provenance = SkillProvenance.entries.firstOrNull { it.wireName == provenanceWire }
                val hasSelectionHeader = fields.getOrNull(4) as? Boolean ?: false
                SkillGeneratedOutput(
                    appliedSkillIds = applied,
                    rationale = rationale,
                    warnings = warnings,
                    provenance = provenance,
                    hasSelectionHeader = hasSelectionHeader,
                )
            },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SkillDynamicGeneratorSection(
    skills: List<Skill>,
    enhancer: SkillPromptEnhancer,
    generation: BackgroundGeneration<SkillEnhanceResult>,
    memory: SkillGeneratorMemory,
    initialDraft: String,
    onUseInEditor: (String) -> Unit,
) {
    val context = LocalContext.current
    val focusManager = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    val generations by generation.state.collectAsStateWithLifecycle()
    val running = generations[SKILLS_KEY]
    val kept = remember { memory.form }
    // Com outro rascunho no editor, os textos antigos não servem mais, salvo os de uma geração ainda não vista.
    val texts = remember { kept?.takeIf { it.initialDraft == initialDraft || running != null } }
    var modeKind by rememberSaveable { mutableStateOf(kept?.modeKind ?: DynamicModeKind.Auto) }
    var manualId by rememberSaveable { mutableStateOf(kept?.manualId ?: BuiltInSkills.REVIEW) }
    var combinedIds by rememberSaveable { mutableStateOf(kept?.combinedIds ?: listOf(BuiltInSkills.REVIEW)) }
    val origin = rememberSaveable { texts?.initialDraft ?: initialDraft }
    var request by rememberSaveable { mutableStateOf(texts?.request ?: initialDraft) }
    var adjustment by rememberSaveable { mutableStateOf(texts?.adjustment.orEmpty()) }
    val generating = running?.busy == true
    var output by rememberSaveable(stateSaver = SkillGeneratedOutput.saver()) {
        mutableStateOf(texts?.output)
    }
    var editableMarkdown by rememberSaveable { mutableStateOf(texts?.markdown.orEmpty()) }
    var errorRes by rememberSaveable { mutableIntStateOf(texts?.errorRes ?: 0) }
    SideEffect {
        memory.form = SkillGeneratorForm(
            modeKind = modeKind,
            manualId = manualId,
            combinedIds = combinedIds,
            initialDraft = origin,
            request = request,
            adjustment = adjustment,
            output = output,
            markdown = editableMarkdown,
            errorRes = errorRes,
        )
    }
    var copiedNotice by remember { mutableStateOf(false) }

    val selectedMode = when (modeKind) {
        DynamicModeKind.Manual -> SkillSelectionMode.Manual(manualId)
        DynamicModeKind.Combined -> SkillSelectionMode.Combined(combinedIds)
        DynamicModeKind.Auto -> SkillSelectionMode.Auto
    }

    val needsSelection = (modeKind == DynamicModeKind.Combined && combinedIds.isEmpty()) ||
        (modeKind == DynamicModeKind.Manual && skills.none { it.id == manualId })

    fun runGenerate() {
        if (generating || request.isBlank() || needsSelection) return
        focusManager.clearFocus(force = true)
        keyboard?.hide()
        errorRes = 0
        copiedNotice = false
        val asked = request
        val mode = selectedMode
        val tweak = adjustment.takeIf { it.isNotBlank() }
        generation.start(SKILLS_KEY) { publish -> enhancer.enhance(asked, mode, tweak, publish) }
    }

    LaunchedEffect(running?.result) {
        when (val result = generation.consume(SKILLS_KEY)) {
            null -> Unit
            is SkillEnhanceResult.Success -> {
                focusManager.clearFocus(force = true)
                keyboard?.hide()
                output = SkillGeneratedOutput.from(result.output)
                editableMarkdown = result.output.markdown
                errorRes = 0
            }
            is SkillEnhanceResult.Failed -> {
                errorRes = when (result.reason) {
                    FailureReason.NoProvider, FailureReason.ChosenUnavailable -> R.string.skills_dynamic_error_no_provider
                    FailureReason.RedactionFailed -> R.string.skills_dynamic_error_redaction
                    else -> R.string.skills_dynamic_error_generic
                }
            }
        }
    }

    Column(
        modifier = Modifier.fillMaxWidth().padding(top = 12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        LensSectionTitle(text = stringResource(R.string.skills_dynamic_title))
        LensIrisSelector(
            DynamicModeKind.entries.map { kind ->
                IrisOption(
                    label = stringResource(kind.labelRes),
                    mark = kind.mark,
                    selected = modeKind == kind,
                    testTag = "skill_kind_${kind.name.lowercase()}",
                    onClick = { modeKind = kind },
                )
            },
        )

        if (modeKind == DynamicModeKind.Auto) {
            LensCaption(stringResource(R.string.skills_dynamic_auto_hint))
        } else {
            val badge = stringResource(R.string.skills_dynamic_tools_badge)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                skills.forEach { skill ->
                    val label = if (skill.referencesExternalToolsOrScripts) "${skillName(skill)} ($badge)" else skillName(skill)
                    val selected = if (modeKind == DynamicModeKind.Manual) {
                        manualId == skill.id
                    } else {
                        skill.id in combinedIds
                    }
                    LensFilterChip(
                        label = label,
                        selected = selected,
                        onClick = {
                            if (modeKind == DynamicModeKind.Manual) {
                                manualId = skill.id
                            } else {
                                combinedIds = if (skill.id in combinedIds) {
                                    combinedIds - skill.id
                                } else {
                                    combinedIds + skill.id
                                }
                            }
                        },
                    )
                }
            }
            val selectedHasTools = skills.any {
                it.referencesExternalToolsOrScripts &&
                    (
                        (modeKind == DynamicModeKind.Manual && it.id == manualId) ||
                            (modeKind == DynamicModeKind.Combined && it.id in combinedIds)
                        )
            }
            if (selectedHasTools) {
                LensNote(text = stringResource(R.string.skills_dynamic_tools_note), borderColor = LensTheme.colors.approval)
            }
            if (needsSelection) {
                LensCaption(stringResource(R.string.skills_dynamic_pick_one))
            }
        }

        SkillTextField(
            value = request,
            onValueChange = { request = it },
            label = stringResource(R.string.skills_dynamic_request_label),
            minLines = 3,
            maxLines = 8,
        )
        SkillTextField(
            value = adjustment,
            onValueChange = { adjustment = it },
            label = stringResource(R.string.skills_dynamic_adjustment_label),
            minLines = 1,
            maxLines = 4,
        )
        LensPrimaryButton(
            text = stringResource(if (generating) R.string.skills_dynamic_generating else R.string.skills_dynamic_generate_ai),
            onClick = ::runGenerate,
            enabled = request.isNotBlank() && !needsSelection && !generating,
            icon = R.drawable.ic_spark,
        )
        if (generating) {
            LensSecondaryButton(
                text = stringResource(R.string.action_cancel),
                onClick = { generation.cancel(SKILLS_KEY) },
                modifier = Modifier.testTag("skill_generate_cancel"),
            )
            val partial = PromptEnvelopeSupport.partialPrompt(running?.partial.orEmpty())
            if (partial.isNotBlank()) PartialText(partial)
        }
        if (errorRes != 0) {
            LensNote(text = stringResource(errorRes), borderColor = LensTheme.colors.error)
            LensSecondaryButton(
                text = stringResource(R.string.skills_dynamic_retry),
                onClick = ::runGenerate,
                enabled = request.isNotBlank() && !needsSelection && !generating,
            )
        }
        output?.let { current ->
            LensCard {
                LensCaption(stringResource(R.string.skills_dynamic_applied_label))
                if (current.appliedSkillIds.isEmpty()) {
                    Text(
                        text = stringResource(
                            if (current.hasSelectionHeader) {
                                R.string.skills_dynamic_none_attributed
                            } else {
                                R.string.skills_dynamic_legacy_no_header
                            },
                        ),
                        style = LensTheme.type.body,
                        color = LensTheme.colors.textSecondary,
                    )
                } else {
                    Text(
                        text = current.appliedSkillIds.joinToString(", "),
                        style = LensTheme.type.body,
                        color = LensTheme.colors.text,
                    )
                    current.provenance?.let { provenance ->
                        LensCaption(stringResource(provenanceLabelRes(provenance)))
                    }
                }
            }
            if (current.rationale.isNotBlank()) {
                LensCard {
                    LensCaption(stringResource(R.string.skills_dynamic_rationale_label))
                    Text(text = current.rationale, style = LensTheme.type.body, color = LensTheme.colors.text)
                }
            }
            current.warnings.forEach { warning ->
                LensNote(text = warning, borderColor = LensTheme.colors.approval)
            }
            SkillTextField(
                value = editableMarkdown,
                onValueChange = {
                    editableMarkdown = it
                    copiedNotice = false
                },
                label = stringResource(R.string.skills_dynamic_result_label),
                minLines = 6,
                maxLines = 16,
            )
            if (copiedNotice) {
                LensCaption(stringResource(R.string.skills_dynamic_copied))
            }
            SkillDynamicSecondaryActions(
                redoEnabled = request.isNotBlank() && !needsSelection && !generating,
                onCopy = {
                    val clipboard = context.getSystemService(ClipboardManager::class.java)
                    clipboard?.setPrimaryClip(ClipData.newPlainText("prompt", editableMarkdown))
                    copiedNotice = true
                },
                onRedo = ::runGenerate,
            )
            LensPrimaryButton(
                text = stringResource(R.string.skills_dynamic_use_editor),
                onClick = { onUseInEditor(editableMarkdown) },
                enabled = editableMarkdown.isNotBlank(),
            )
        }
    }
}

@StringRes
private fun provenanceLabelRes(provenance: SkillProvenance): Int = when (provenance) {
    SkillProvenance.SuggestedFromSummary -> R.string.skills_dynamic_provenance_suggested
    SkillProvenance.InstructionsIncluded -> R.string.skills_dynamic_provenance_included
    SkillProvenance.ConfirmedInvocation -> R.string.skills_dynamic_provenance_confirmed
}

@Composable
private fun SkillDynamicSecondaryActions(
    redoEnabled: Boolean,
    onCopy: () -> Unit,
    onRedo: () -> Unit,
) {
    val fontScale = LocalConfiguration.current.fontScale
    BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
        val copyButton: @Composable (Modifier) -> Unit = { own ->
            LensSecondaryButton(
                text = stringResource(R.string.skills_dynamic_copy),
                onClick = onCopy,
                modifier = own,
            )
        }
        val redoButton: @Composable (Modifier) -> Unit = { own ->
            LensSecondaryButton(
                text = stringResource(R.string.skills_dynamic_redo),
                onClick = onRedo,
                enabled = redoEnabled,
                modifier = own,
            )
        }
        if (shouldStackSecondaryActions(maxWidth.value, fontScale)) {
            Column(
                verticalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                copyButton(Modifier)
                redoButton(Modifier)
            }
        } else {
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                copyButton(Modifier.weight(1f))
                redoButton(Modifier.weight(1f))
            }
        }
    }
}

@Composable
private fun SkillGroupRows(title: String, skills: List<Skill>, onOpen: (String) -> Unit) {
    LensSectionTitle(text = title)
    skills.forEach { skill -> SkillRow(skill, onClick = { onOpen(skill.id) }) }
}

@Composable
internal fun SkillRow(skill: Skill, onClick: () -> Unit) {
    val colors = LensTheme.colors
    LensListRow(
        headline = skillName(skill),
        supporting = if (skill.compatible) skillDescription(skill) else stringResource(R.string.skill_inactive),
        leading = { LensTile(icon = skillIcon(skill), tint = if (skill.compatible) colors.text else colors.textSecondary) },
        trailing = {
            Icon(
                painter = painterResource(R.drawable.ic_arrow_right),
                contentDescription = null,
                tint = colors.textSecondary,
                modifier = Modifier.size(18.dp),
            )
        },
        onClick = onClick,
        horizontalPadding = 0.dp,
    )
}

/** Nome e texto do arquivo, no máximo [MAX_IMPORT_BYTES]. Nulo se não der para ler. */
private fun readSkillFile(context: Context, uri: Uri): Pair<String?, String>? = try {
    val resolver = context.contentResolver
    val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
        if (cursor.moveToFirst()) cursor.getString(0) else null
    }
    val bytes = resolver.openInputStream(uri)?.use { input ->
        val out = java.io.ByteArrayOutputStream()
        val buffer = ByteArray(8 * 1024)
        while (out.size() <= MAX_IMPORT_BYTES) {
            val read = input.read(buffer)
            if (read < 0) break
            out.write(buffer, 0, read)
        }
        out.toByteArray()
    }
    if (bytes == null || bytes.any { it == 0.toByte() }) null else name to bytes.toString(Charsets.UTF_8)
} catch (failed: IOException) {
    null
} catch (denied: SecurityException) {
    null
} catch (unsupported: IllegalArgumentException) {
    null
}

@Composable
private fun SkillImportPreview(preview: SkillPreview, onInstall: () -> Unit, onCancel: () -> Unit) {
    val skill = preview.skill
    LensScreenTitle(text = stringResource(R.string.skill_import_title))
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        LensCard {
            Text(text = skill.name, style = LensTheme.type.appName, color = LensTheme.colors.text)
            if (skill.description.isNotEmpty()) {
                Text(text = skill.description, style = LensTheme.type.body, color = LensTheme.colors.textSecondary)
            }
        }
        val installed = preview.installed
        if (preview.unchanged) {
            LensNote(text = stringResource(R.string.skill_import_unchanged))
        } else if (installed != null) {
            LensNote(
                text = stringResource(R.string.skill_import_conflict, installed.version, skill.version),
                borderColor = LensTheme.colors.approval,
            )
        }
        SkillBlockNotes(skill)
        SkillFacts(skill)
        LensSectionTitle(text = stringResource(R.string.skill_instructions))
        SkillInstructions(skill.instructions)
        LensPrimaryButton(
            text = stringResource(
                when {
                    !skill.compatible -> R.string.skill_import_inactive_action
                    installed != null -> R.string.skill_import_replace
                    else -> R.string.skill_import_action
                },
            ),
            onClick = onInstall,
            enabled = !preview.unchanged,
        )
        LensSecondaryButton(text = stringResource(R.string.action_cancel), onClick = onCancel)
    }
}

@Composable
private fun SkillInstructions(text: String) {
    LensCard {
        Text(text = text, style = LensTheme.type.caption, color = LensTheme.colors.textSecondary)
    }
}

@Composable
private fun SkillBlockNotes(skill: Skill) {
    skill.blocks.forEach { block ->
        LensNote(
            text = stringResource(
                when (block) {
                    SkillBlock.NeedsTools -> R.string.skill_block_tools
                    SkillBlock.HasScripts -> R.string.skill_block_scripts
                    SkillBlock.TooLarge -> R.string.skill_block_large
                },
            ),
            borderColor = LensTheme.colors.approval,
        )
    }
}

/** Origem, versão, licença, idioma e o que a skill pode fazer. */
@Composable
private fun SkillFacts(skill: Skill) {
    val builtIn = skill.origin == SkillOrigin.BuiltIn
    Column {
        Fact(R.string.skill_fact_origin, if (builtIn) stringResource(R.string.skill_origin_app) else skill.source ?: stringResource(R.string.skill_origin_file))
        Fact(R.string.skill_fact_version, skill.version.toString())
        Fact(R.string.skill_fact_license, if (builtIn) stringResource(R.string.skill_license_app) else skill.license ?: stringResource(R.string.skill_unknown))
        Fact(R.string.skill_fact_language, if (builtIn) stringResource(R.string.skill_language_request) else skill.language ?: stringResource(R.string.skill_unknown))
        Fact(
            R.string.skill_fact_capability,
            stringResource(
                when (skill.capability) {
                    SkillCapability.AsksQuestions -> R.string.skill_capability_asks
                    SkillCapability.WritesDocument -> R.string.skill_capability_writes
                    SkillCapability.GuidesChat -> R.string.skill_capability_guides
                },
            ),
        )
    }
}

@Composable
private fun Fact(label: Int, value: String) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        LensCaption(stringResource(label), modifier = Modifier.weight(0.38f))
        Text(
            text = value,
            style = LensTheme.type.caption,
            color = LensTheme.colors.text,
            modifier = Modifier.weight(0.62f),
        )
    }
}

/** Uma skill: o que faz, de onde veio e o início em uma conversa nova. */
@Composable
fun SkillDetailContent(
    skills: SkillSessions,
    useCases: AgentUseCases,
    skillId: String,
    /** Texto do editor, oferecido como pedido. Só vai a algum lugar quando a pessoa começa. */
    draft: String,
    onStarted: (String) -> Unit,
    onOpenAccounts: () -> Unit,
    onRemoved: () -> Unit,
) {
    val catalog = skills.catalog
    val state by catalog.state.collectAsStateWithLifecycle()
    val skill = remember(state, skillId) { catalog.find(skillId) }
    if (skill == null) {
        if (state.status != SkillCatalogStatus.Loading) {
            LensEmptyState(
                icon = R.drawable.ic_file,
                title = stringResource(R.string.skill_missing_title),
                body = stringResource(R.string.skill_unavailable),
            )
        }
        return
    }
    var goal by rememberSaveable(skillId) { mutableStateOf(draft) }
    var notice by remember { mutableIntStateOf(0) }
    var starting by remember { mutableStateOf(false) }
    var confirmRemove by remember { mutableStateOf(false) }
    val ready by remember(useCases) { useCases.readyAccounts() }.collectAsStateWithLifecycle(initialValue = emptyList())
    val scope = rememberCoroutineScope()

    fun start(once: Boolean) {
        if (starting) return
        starting = true
        scope.launch {
            try {
                val created = useCases.newConversation()
                if (created == null) {
                    notice = R.string.contas_new_conversation_failed
                    return@launch
                }
                val outcome = if (skill.capability == SkillCapability.GuidesChat) {
                    if (skills.guide(created, skill.id, once)) useCases.store.send(created, goal) else SendOutcome.SkillUnavailable
                } else {
                    skills.start(created, skill.id, goal, goal)
                }
                if (outcome is SendOutcome.Started) {
                    notice = 0
                    onStarted(created)
                } else {
                    useCases.store.deleteSession(created)
                    notice = sendFailureNotice(outcome)
                }
            } finally {
                starting = false
            }
        }
    }

    LensScreenTitle(text = skillName(skill))
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        val description = skillDescription(skill)
        if (description.isNotEmpty()) Text(text = description, style = LensTheme.type.body, color = LensTheme.colors.textSecondary)
        SkillBlockNotes(skill)
        if (skill.compatible) {
            SkillTextField(
                value = goal,
                onValueChange = { goal = it },
                label = stringResource(R.string.skill_goal_label),
                minLines = 3,
                maxLines = 10,
            )
            if (notice != 0) LensNote(text = stringResource(notice), borderColor = LensTheme.colors.error)
            if (ready.isEmpty()) {
                LensNote(text = stringResource(R.string.contas_none_connected))
                LensPrimaryButton(text = stringResource(R.string.contas_title), onClick = onOpenAccounts)
            } else {
                LensPrimaryButton(
                    text = stringResource(R.string.skill_start),
                    onClick = { start(once = false) },
                    enabled = goal.isNotBlank() && !starting,
                )
                if (skill.capability == SkillCapability.GuidesChat) {
                    LensSecondaryButton(
                        text = stringResource(R.string.skill_guide_once),
                        onClick = { start(once = true) },
                        enabled = goal.isNotBlank() && !starting,
                    )
                }
            }
        }
        LensSectionTitle(text = stringResource(R.string.skill_about))
        SkillFacts(skill)
        if (skill.origin == SkillOrigin.Imported) {
            LensSectionTitle(text = stringResource(R.string.skill_instructions))
            SkillInstructions(skill.instructions)
            if (confirmRemove) {
                LensNote(text = stringResource(R.string.skill_remove_confirm), borderColor = LensTheme.colors.approval)
                LensPrimaryButton(
                    text = stringResource(R.string.skill_remove),
                    onClick = {
                        scope.launch {
                            if (catalog.remove(skill.id)) onRemoved() else notice = R.string.skill_save_failed
                        }
                    },
                )
                LensSecondaryButton(text = stringResource(R.string.action_cancel), onClick = { confirmRemove = false })
            } else {
                LensSecondaryButton(
                    text = stringResource(R.string.skill_remove),
                    icon = R.drawable.ic_trash,
                    onClick = { confirmRemove = true },
                )
            }
        }
    }
}
