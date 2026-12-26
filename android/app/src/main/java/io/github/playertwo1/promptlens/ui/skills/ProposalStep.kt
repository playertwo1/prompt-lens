package io.github.playertwo1.promptlens.ui.skills

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.SendOutcome
import io.github.playertwo1.promptlens.agent.SessionStore
import io.github.playertwo1.promptlens.skills.DiffKind
import io.github.playertwo1.promptlens.skills.DiffLine
import io.github.playertwo1.promptlens.skills.Interview
import io.github.playertwo1.promptlens.skills.lineDiff
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSegmented
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.editor.ResultSections
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.delay

private const val PROPOSAL = 0
private const val ORIGINAL = 1
private const val EDIT_SAVE_DELAY_MS = 500L

/** Documento de Planejar ou Revisar prompt (A07). Nada substitui o original sem um toque. */
@Composable
internal fun ProposalStep(
    session: ChatSession,
    interview: Interview,
    store: SessionStore,
    host: SkillHost,
    onView: (SkillView) -> Unit,
    report: (SendOutcome) -> Unit,
) {
    val openHeading = stringResource(R.string.proposal_open_heading)
    val messageId = interview.proposal?.messageId ?: return
    val saved = host.skills.proposalText(session, openHeading) ?: return
    var tab by rememberSaveable(messageId) { mutableIntStateOf(PROPOSAL) }
    var edit by rememberDraft(session.isPrivate, messageId) { saved }
    var libraryResult by remember(messageId) { mutableStateOf<Boolean?>(null) }
    val title = session.skill?.let { host.skills.catalog.find(it.id) }?.let { skillName(it) }.orEmpty()

    val latestSaved by rememberUpdatedState(saved)

    fun keepEdit() {
        if (edit != latestSaved) host.skills.editProposal(session.id, messageId, edit)
    }

    /** Texto gravado e com segredos mascarados, que é o que sai desta tela. */
    fun finalText(): String {
        keepEdit()
        return store.sessions.value.firstOrNull { it.id == session.id }?.let { host.skills.proposalText(it, openHeading) } ?: saved
    }
    LaunchedEffect(edit) {
        delay(EDIT_SAVE_DELAY_MS)
        keepEdit()
    }
    // Sair antes da pausa de digitação não perde o último trecho.
    DisposableEffect(messageId) { onDispose { keepEdit() } }

    Text(
        text = title,
        style = LensTheme.type.title,
        color = LensTheme.colors.text,
        modifier = Modifier.semantics { heading() },
    )
    LensSegmented(
        options = listOf(
            stringResource(R.string.proposal_tab),
            stringResource(R.string.result_tab_original),
            stringResource(R.string.result_tab_edit),
        ),
        selectedIndex = tab,
        onSelect = { tab = it },
    )
    if (interview.proposalStale) {
        val turn = stringResource(R.string.proposal_regenerate)
        LensNote(text = stringResource(R.string.proposal_stale), borderColor = LensTheme.colors.approval)
        LensSecondaryButton(text = turn, onClick = { report(host.skills.askNext(session.id, turn)) })
    }
    when (tab) {
        PROPOSAL -> LensCard { ResultSections(text = edit) }
        ORIGINAL -> OriginalAndDiff(interview.goal, edit)
        else -> SkillTextField(
            value = edit,
            onValueChange = {
                edit = it
                libraryResult = null
            },
            label = stringResource(R.string.proposal_tab),
            minLines = 8,
            maxLines = Int.MAX_VALUE,
        )
    }
    val decided = interview.decided.size
    if (decided > 0) {
        LensListRow(
            headline = pluralStringResource(R.plurals.proposal_decisions, decided, decided),
            supporting = stringResource(R.string.proposal_see_decisions),
            horizontalPadding = 0.dp,
            leading = { LensTile(icon = R.drawable.ic_check) },
            trailing = {
                Icon(
                    painter = painterResource(R.drawable.ic_arrow_right),
                    contentDescription = null,
                    tint = LensTheme.colors.textSecondary,
                    modifier = Modifier.size(18.dp),
                )
            },
            onClick = { onView(SkillView.Decisions) },
        )
    }
    if (interview.open.isNotEmpty()) {
        LensNote(
            text = stringResource(R.string.proposal_open, interview.open.joinToString(" · ") { it.question }),
            borderColor = LensTheme.colors.approval,
        )
    }
    when (libraryResult) {
        true -> LensNote(text = stringResource(R.string.proposal_saved), borderColor = LensTheme.colors.success)
        false -> LensNote(text = stringResource(R.string.library_notice_save_failed), borderColor = LensTheme.colors.error)
        null -> Unit
    }
    LensPrimaryButton(
        text = stringResource(R.string.proposal_use),
        onClick = { host.useInEditor(finalText()) },
        enabled = edit.isNotBlank(),
        icon = R.drawable.ic_check,
    )
    // A biblioteca fica no aparelho; conversa privada não deixa rastro nela.
    if (!session.isPrivate) {
        LensSecondaryButton(
            text = stringResource(R.string.proposal_save),
            onClick = { libraryResult = host.saveToLibrary(session.title.ifBlank { title }, finalText()) },
            enabled = edit.isNotBlank() && libraryResult != true,
            icon = R.drawable.ic_nav_book,
        )
    }
    QuietButton(R.string.interview_show_messages) { onView(SkillView.Messages) }
}

/** O pedido como foi escrito e o que mudou, linha a linha. A mudança tem sinal e texto, não só cor. */
@Composable
private fun OriginalAndDiff(original: String, proposal: String) {
    val colors = LensTheme.colors
    val diff = remember(original, proposal) { lineDiff(original, proposal) }
    Text(text = original, style = LensTheme.type.body, color = colors.text)
    LensCard {
        LensCaption(stringResource(R.string.proposal_changes))
        DiffLines(diff.filter { it.kind == DiffKind.Same || it.text.isNotBlank() })
    }
}

/** Mudanças linha a linha, com sinal e descrição além da cor. */
@Composable
internal fun DiffLines(lines: List<DiffLine>) {
    val colors = LensTheme.colors
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        lines.forEach { line ->
            val label = when (line.kind) {
                DiffKind.Added -> stringResource(R.string.diff_added, line.text)
                DiffKind.Removed -> stringResource(R.string.diff_removed, line.text)
                DiffKind.Same -> line.text
            }
            Row(
                modifier = Modifier.fillMaxWidth().semantics(mergeDescendants = true) { contentDescription = label },
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    text = when (line.kind) {
                        DiffKind.Added -> "+"
                        DiffKind.Removed -> "−"
                        DiffKind.Same -> " "
                    },
                    style = LensTheme.type.code,
                    fontWeight = FontWeight.Bold,
                    color = if (line.kind == DiffKind.Added) colors.success else colors.error,
                )
                Text(
                    text = line.text,
                    style = LensTheme.type.caption,
                    color = if (line.kind == DiffKind.Same) colors.textSecondary else colors.text,
                    textDecoration = if (line.kind == DiffKind.Removed) TextDecoration.LineThrough else null,
                )
            }
        }
    }
}
