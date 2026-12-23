package io.github.playertwo1.promptlens.ui.skills

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.skills.SectionApplyResult
import io.github.playertwo1.promptlens.skills.SectionConflictReason
import io.github.playertwo1.promptlens.skills.SectionExtraction
import io.github.playertwo1.promptlens.skills.SectionPreviewResult
import io.github.playertwo1.promptlens.skills.SectionRejection
import io.github.playertwo1.promptlens.skills.SectionSaveOutcome
import io.github.playertwo1.promptlens.skills.SkillSectionStoreStatus
import io.github.playertwo1.promptlens.skills.SkillSections
import io.github.playertwo1.promptlens.skills.sanitizeProjectLabel
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.launch

private data class SectionFeedback(val message: String, val isError: Boolean)

/**
 * Painel "Personalizar saída" (S16): acessível apenas a partir da skill Planejar em uma conversa
 * vinculada a um projeto (pelo id/chave). Exibe base, trecho local editável e resultado final,
 * além de conflito com Refazer/Descartar, Salvar e Restaurar original.
 */
@Composable
fun SkillSectionCustomizationPanel(
    session: ChatSession,
    host: SkillHost,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val projectId = session.projectId?.takeIf { it.isNotBlank() } ?: return
    val baseSkill = host.skills.catalog.find(SkillSections.ALLOWED_BASE) ?: return
    val sectionsState by host.skills.sections.state.collectAsStateWithLifecycle()
    val savedOverride = remember(sectionsState, session.id, session.isPrivate, projectId) {
        host.skills.sectionOverrideFor(session)
    }
    val savedStatus = remember(sectionsState, baseSkill, session.id, session.isPrivate, projectId) {
        host.skills.sectionStatusFor(session)
    }
    val baseExtraction = remember(baseSkill.instructions) {
        SkillSections.extractSection(baseSkill.instructions, SkillSections.ALLOWED_ANCHOR)
    }
    val baseBody = (baseExtraction as? SectionExtraction.Found)?.body.orEmpty()
    val projectLabel = sanitizeProjectLabel(session.projectName ?: projectId) ?: projectId

    var draft by rememberDraft(
        session.isPrivate,
        session.id,
        projectId,
        savedOverride?.replacement,
        savedOverride?.digest,
    ) {
        savedOverride?.replacement ?: baseBody
    }
    var feedback by remember(session.id, projectId) { mutableStateOf<SectionFeedback?>(null) }
    var saving by remember(session.id) { mutableStateOf(false) }
    val scope = rememberCoroutineScope()

    val preview = remember(baseSkill, session.id, projectId, draft) {
        host.skills.previewSection(session, draft)
    }
    val savedMessage = stringResource(
        if (session.isPrivate) R.string.section_editor_saved_private else R.string.section_editor_saved,
    )
    val restoredMessage = stringResource(R.string.section_editor_restored)
    val redoHintMessage = stringResource(R.string.section_conflict_redo_hint)
    val redoUnavailableMessage = stringResource(R.string.section_conflict_redo_unavailable, SkillSections.ALLOWED_ANCHOR)
    val newerMessage = stringResource(R.string.section_storage_newer)
    val readFailedMessage = stringResource(R.string.section_storage_read_failed)
    val saveFailedMessage = stringResource(R.string.section_storage_save_failed)
    val rejectUnauthorized = stringResource(R.string.section_reject_unauthorized)
    val rejectMissingProject = stringResource(R.string.section_reject_missing_project)
    val rejectEmpty = stringResource(R.string.section_reject_empty)
    val rejectHeading = stringResource(R.string.section_reject_heading)
    val rejectPermissions = stringResource(R.string.section_reject_permissions_tools)
    val conflictMissing = stringResource(R.string.section_conflict_missing, SkillSections.ALLOWED_ANCHOR)
    val conflictDuplicated = stringResource(R.string.section_conflict_duplicated, SkillSections.ALLOWED_ANCHOR)
    val conflictModified = stringResource(R.string.section_conflict_modified, SkillSections.ALLOWED_ANCHOR)
    val conflictInvalid = stringResource(R.string.section_conflict_invalid)

    fun rejectionText(rejection: SectionRejection): String = when (rejection) {
        SectionRejection.UnauthorizedTarget -> rejectUnauthorized
        SectionRejection.MissingProject -> rejectMissingProject
        SectionRejection.EmptyReplacement -> rejectEmpty
        SectionRejection.HeadingNotAllowed -> rejectHeading
        SectionRejection.PermissionsOrToolsNotAllowed -> rejectPermissions
    }

    fun conflictText(reason: SectionConflictReason): String = when (reason) {
        SectionConflictReason.AnchorMissing -> conflictMissing
        SectionConflictReason.AnchorDuplicated -> conflictDuplicated
        SectionConflictReason.SectionModified -> conflictModified
        is SectionConflictReason.InvalidDeclaration -> conflictInvalid
    }

    fun outcomeError(outcome: SectionSaveOutcome): String? = when (outcome) {
        is SectionSaveOutcome.Saved, SectionSaveOutcome.Removed -> null
        is SectionSaveOutcome.Rejected -> rejectionText(outcome.rejection)
        is SectionSaveOutcome.BaseConflict -> conflictText(outcome.reason)
        SectionSaveOutcome.NewerVersion -> newerMessage
        SectionSaveOutcome.ReadFailed -> readFailedMessage
        SectionSaveOutcome.SaveFailed -> saveFailedMessage
    }

    val storageBlocked = !session.isPrivate && !sectionsState.writable

    Column(modifier = modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(
            text = stringResource(R.string.section_editor_title),
            style = LensTheme.type.title,
            color = LensTheme.colors.text,
            modifier = Modifier.semantics { heading() },
        )
        LensCaption(stringResource(R.string.section_editor_subtitle, SkillSections.ALLOWED_ANCHOR))
        LensCaption(stringResource(R.string.section_editor_project, projectLabel))
        if (session.isPrivate) {
            LensNote(text = stringResource(R.string.section_editor_private_note))
        }
        if (!session.isPrivate && sectionsState.status == SkillSectionStoreStatus.NewerVersion) {
            LensNote(text = newerMessage, borderColor = LensTheme.colors.error)
        } else if (!session.isPrivate && sectionsState.status == SkillSectionStoreStatus.ReadFailed) {
            LensNote(text = readFailedMessage, borderColor = LensTheme.colors.error)
        }
        if (savedStatus is SectionApplyResult.Conflict) {
            LensCard {
                LensNote(
                    text = conflictText(savedStatus.reason),
                    borderColor = LensTheme.colors.approval,
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    LensSecondaryButton(
                        text = stringResource(R.string.section_conflict_redo),
                        onClick = {
                            if (baseExtraction is SectionExtraction.Found) {
                                draft = baseExtraction.body
                                feedback = SectionFeedback(redoHintMessage, isError = false)
                            } else {
                                feedback = SectionFeedback(redoUnavailableMessage, isError = true)
                            }
                        },
                        enabled = !saving,
                        modifier = Modifier.weight(1f),
                    )
                    LensSecondaryButton(
                        text = stringResource(R.string.section_conflict_discard),
                        onClick = {
                            if (saving) return@LensSecondaryButton
                            saving = true
                            scope.launch {
                                try {
                                    val outcome = host.skills.restoreSectionOriginal(session)
                                    val error = outcomeError(outcome)
                                    if (error != null) {
                                        feedback = SectionFeedback(error, isError = true)
                                    } else {
                                        draft = baseBody
                                        feedback = SectionFeedback(restoredMessage, isError = false)
                                    }
                                } finally {
                                    saving = false
                                }
                            }
                        },
                        enabled = !saving && !storageBlocked,
                        modifier = Modifier.weight(1f),
                    )
                }
            }
        }
        feedback?.let { current ->
            LensNote(
                text = current.message,
                borderColor = if (current.isError) LensTheme.colors.error else LensTheme.colors.success,
            )
        }

        BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
            val sideBySide = maxWidth >= 600.dp
            if (sideBySide) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    BaseSectionBlock(
                        baseText = baseBody.ifEmpty { baseSkill.instructions },
                        modifier = Modifier.weight(1f),
                    )
                    LocalSectionBlock(
                        draft = draft,
                        onDraftChange = {
                            draft = it
                            feedback = null
                        },
                        modifier = Modifier.weight(1f),
                    )
                }
            } else {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    BaseSectionBlock(baseText = baseBody.ifEmpty { baseSkill.instructions })
                    LocalSectionBlock(
                        draft = draft,
                        onDraftChange = {
                            draft = it
                            feedback = null
                        },
                    )
                }
            }
        }

        LensSectionTitle(text = stringResource(R.string.section_editor_result_title))
        when (preview) {
            is SectionPreviewResult.Ready -> {
                LensCard {
                    Text(
                        text = preview.resultText,
                        style = LensTheme.type.caption,
                        color = LensTheme.colors.text,
                        modifier = Modifier.testTag("section_result_preview"),
                    )
                }
            }
            is SectionPreviewResult.Invalid -> {
                LensNote(
                    text = rejectionText(preview.rejection),
                    borderColor = LensTheme.colors.error,
                )
            }
            is SectionPreviewResult.BaseUnavailable -> {
                LensNote(
                    text = conflictText(preview.reason),
                    borderColor = LensTheme.colors.approval,
                )
            }
            null -> Unit
        }

        LensPrimaryButton(
            text = stringResource(R.string.section_editor_save),
            onClick = {
                if (saving) return@LensPrimaryButton
                saving = true
                scope.launch {
                    try {
                        val outcome = host.skills.saveSectionOverride(session, draft)
                        val error = outcomeError(outcome)
                        feedback = if (error != null) {
                            SectionFeedback(error, isError = true)
                        } else {
                            SectionFeedback(savedMessage, isError = false)
                        }
                    } finally {
                        saving = false
                    }
                }
            },
            enabled = !saving && !storageBlocked,
        )
        LensSecondaryButton(
            text = stringResource(R.string.section_editor_restore),
            onClick = {
                if (saving) return@LensSecondaryButton
                if (savedOverride == null) {
                    draft = baseBody
                    feedback = SectionFeedback(restoredMessage, isError = false)
                    return@LensSecondaryButton
                }
                saving = true
                scope.launch {
                    try {
                        val outcome = host.skills.restoreSectionOriginal(session)
                        val error = outcomeError(outcome)
                        if (error != null) {
                            feedback = SectionFeedback(error, isError = true)
                        } else {
                            draft = baseBody
                            feedback = SectionFeedback(restoredMessage, isError = false)
                        }
                    } finally {
                        saving = false
                    }
                }
            },
            enabled = !saving && (savedOverride != null || draft != baseBody) && (savedOverride == null || !storageBlocked),
        )
        LensSecondaryButton(text = stringResource(R.string.action_back), onClick = onClose)
    }
}

@Composable
private fun BaseSectionBlock(baseText: String, modifier: Modifier = Modifier) {
    Column(modifier = modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        LensSectionTitle(text = stringResource(R.string.section_editor_base_title))
        LensCard {
            LensCaption(SkillSections.ALLOWED_ANCHOR)
            Text(
                text = baseText,
                style = LensTheme.type.caption,
                color = LensTheme.colors.textSecondary,
                modifier = Modifier.testTag("section_base_preview"),
            )
        }
    }
}

@Composable
private fun LocalSectionBlock(
    draft: String,
    onDraftChange: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(modifier = modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        LensSectionTitle(text = stringResource(R.string.section_editor_local_title))
        SkillTextField(
            value = draft,
            onValueChange = onDraftChange,
            label = stringResource(R.string.section_editor_local_label, SkillSections.ALLOWED_ANCHOR),
            minLines = 4,
            maxLines = 12,
            modifier = Modifier.testTag("section_local_input"),
        )
    }
}

/** Aviso compacto de conflito exibido na conversa quando a personalização de Planejar não bate com a base. */
@Composable
fun SectionConflictBanner(
    session: ChatSession,
    host: SkillHost,
) {
    val sectionsState by host.skills.sections.state.collectAsStateWithLifecycle()
    val status = remember(sectionsState, session.id, session.projectId, session.isPrivate, session.skill) {
        host.skills.sectionStatusFor(session)
    }
    // Arquivo ilegível: a personalização pode existir e não está valendo. A pessoa precisa saber antes de enviar.
    val unreadable = when (sectionsState.status) {
        SkillSectionStoreStatus.NewerVersion -> R.string.section_storage_newer
        SkillSectionStoreStatus.ReadFailed -> R.string.section_storage_read_failed
        else -> null
    }
    if (!session.isPrivate && unreadable != null) {
        LensNote(text = stringResource(unreadable), borderColor = LensTheme.colors.error)
        return
    }
    if (status !is SectionApplyResult.Conflict) return
    LensNote(
        text = stringResource(R.string.section_conflict_banner),
        borderColor = LensTheme.colors.approval,
    )
}
