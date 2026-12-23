package io.github.playertwo1.promptlens.ui.editor

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.ContextLevel
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.MAX_CONTEXT_LEVEL
import io.github.playertwo1.promptlens.editor.MIN_CONTEXT_LEVEL
import io.github.playertwo1.promptlens.editor.PayloadBuilder
import io.github.playertwo1.promptlens.editor.PayloadResult
import io.github.playertwo1.promptlens.editor.PayloadSource
import io.github.playertwo1.promptlens.editor.PreparedPayload
import io.github.playertwo1.promptlens.editor.contextLevelOf
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.skills.InstructionOriginsSection
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensIconButton
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensProgress
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Trecho da prévia mostrado na tela (o envio completo não é limitado por isto). */
private const val PREVIEW_CHARS = 4_000

/**
 * Contexto, nível e fontes (tela 03). Tudo vem do mesmo [PayloadBuilder] que o envio usa: as fontes
 * listadas são exatamente as que entram na prévia, já mascaradas.
 */
@Composable
fun ContextContent(
    session: EditorSession,
    onApply: () -> Unit,
) {
    val state by session.state.collectAsStateWithLifecycle()
    val draft = state.draft
    val colors = LensTheme.colors
    val level = contextLevelOf(draft.level)
    val result by produceState<PayloadResult?>(initialValue = null, draft) {
        value = withContext(Dispatchers.Default) { session.buildPreview(draft) }
    }

    LensScreenTitle(text = stringResource(R.string.context_title))

    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LensCaption(stringResource(R.string.context_depth))
        Spacer(Modifier.weight(1f))
        Text(
            text = stringResource(
                R.string.context_depth_value,
                levelName(level),
                draft.level,
                MAX_CONTEXT_LEVEL,
            ),
            fontSize = 15.sp,
            fontWeight = FontWeight.SemiBold,
            color = colors.accent,
        )
    }
    Spacer(Modifier.height(8.dp))
    Row(
        modifier = Modifier.fillMaxWidth().selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        (MIN_CONTEXT_LEVEL..MAX_CONTEXT_LEVEL).forEach { number ->
            val selected = number == draft.level
            Box(
                modifier = Modifier
                    .weight(1f)
                    .height(48.dp)
                    .clip(RoundedCornerShape(14.dp))
                    .background(if (selected) colors.accent.copy(alpha = SELECTED_ALPHA) else colors.surface)
                    .selectable(
                        selected = selected,
                        role = Role.RadioButton,
                        onClick = { session.setLevel(number) },
                    ),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = stringResource(R.string.context_level_number, number),
                    fontSize = 14.sp,
                    fontWeight = FontWeight.Bold,
                    color = if (selected) colors.accent else colors.text,
                )
            }
        }
    }
    Spacer(Modifier.height(8.dp))
    LensCaption(levelDescription(level))

    LensSectionTitle(text = stringResource(R.string.context_sources))
    val payload = (result as? PayloadResult.Ready)?.payload
    if (result is PayloadResult.Blocked) LensNote(stringResource(R.string.failure_redaction))
    if (payload != null) {
        SourceRows(payload = payload, draftName = stringResource(R.string.context_source_draft), onRemove = session::removeAttachment)
        if (payload.maskedSecrets > 0) {
            Spacer(Modifier.height(12.dp))
            LensNote(
                text = pluralStringResource(R.plurals.masked_secrets, payload.maskedSecrets, payload.maskedSecrets),
                borderColor = colors.approval,
            )
        }
    }

    Spacer(Modifier.height(12.dp))
    LensCard {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = stringResource(R.string.context_budget_title),
                style = LensTheme.type.action,
                color = colors.text,
                modifier = Modifier.weight(1f),
            )
            if (payload != null && level.budget > 0) {
                val fraction = (payload.usedChars.toFloat() / level.budget).coerceIn(0f, 1f)
                // Rascunho pequeno com orçamento grande: 0% enganaria; qualquer uso não nulo mostra "<1%".
                val percent = (fraction * 100).toInt()
                Text(
                    text = if (percent == 0 && fraction > 0f) {
                        stringResource(R.string.context_budget_under_one)
                    } else {
                        stringResource(R.string.context_budget_percent, percent)
                    },
                    fontSize = 14.sp,
                    fontWeight = FontWeight.Bold,
                    color = colors.accent,
                )
            }
        }
        Spacer(Modifier.height(12.dp))
        val fraction = if (payload != null && level.budget > 0) {
            (payload.usedChars.toFloat() / level.budget).coerceIn(0f, 1f)
        } else {
            0f
        }
        LensProgress(fraction = fraction)
        Spacer(Modifier.height(8.dp))
        LensCaption(
            if (level.budget > 0) {
                stringResource(R.string.context_budget_detail, payload?.usedChars ?: 0, level.budget)
            } else {
                stringResource(R.string.context_budget_off)
            },
        )
    }

    if (payload != null) {
        Spacer(Modifier.height(12.dp))
        LensSectionTitle(text = stringResource(R.string.preview_title))
        LensCaption(stringResource(R.string.preview_detail))
        Spacer(Modifier.height(8.dp))
        LensCard {
            val preview = payload.preview
            val shown = if (preview.length > PREVIEW_CHARS) preview.take(PREVIEW_CHARS) else preview
            Text(text = shown, style = LensTheme.type.code, color = colors.text)
            if (preview.length > PREVIEW_CHARS) {
                Spacer(Modifier.height(8.dp))
                LensCaption(stringResource(R.string.preview_truncated, PREVIEW_CHARS))
            }
        }
        Spacer(Modifier.height(8.dp))
        InstructionOriginsSection(origins = payload.origins)
    }

    Spacer(Modifier.height(16.dp))
    LensPrimaryButton(
        text = stringResource(R.string.action_apply_context),
        onClick = onApply,
        icon = R.drawable.ic_check,
    )
}

@Composable
private fun SourceRows(
    payload: PreparedPayload,
    draftName: String,
    onRemove: (String) -> Unit,
) {
    payload.sources.forEachIndexed { index, source ->
        if (index > 0) LensRowDivider()
        if (source.attachmentId == null) {
            SourceRow(
                title = draftName,
                supporting = stringResource(R.string.context_source_draft_detail, source.chars, source.estimatedTokens),
                notes = emptyList(),
                onRemove = null,
            )
        } else {
            SourceRow(
                title = source.name,
                supporting = stringResource(R.string.context_attachment_detail, source.chars, source.estimatedTokens),
                notes = sourceNotes(source),
                onRemove = { onRemove(source.attachmentId) },
                removeLabel = stringResource(R.string.remove_source_cd, source.name),
            )
        }
    }
    payload.omittedSources.forEach { name ->
        LensRowDivider()
        SourceRow(
            title = name,
            supporting = stringResource(R.string.context_source_omitted),
            notes = emptyList(),
            onRemove = null,
            included = false,
        )
    }
}

@Composable
private fun sourceNotes(source: PayloadSource): List<String> = buildList {
    if (source.truncated) add(stringResource(R.string.context_source_truncated))
    if (source.maskedSecrets > 0) {
        add(pluralStringResource(R.plurals.masked_secrets, source.maskedSecrets, source.maskedSecrets))
    }
}

@Composable
private fun SourceRow(
    title: String,
    supporting: String,
    notes: List<String>,
    onRemove: (() -> Unit)?,
    removeLabel: String = "",
    included: Boolean = true,
) {
    val colors = LensTheme.colors
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LensTile(icon = R.drawable.ic_file, tint = if (included) colors.text else colors.control)
        Spacer(Modifier.width(13.dp))
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = title,
                style = LensTheme.type.action,
                color = if (included) colors.text else colors.control,
            )
            Spacer(Modifier.height(4.dp))
            LensCaption(supporting)
            notes.forEach { note -> LensCaption(note, color = colors.approval) }
        }
        if (onRemove != null) {
            LensIconButton(
                painter = painterResource(R.drawable.ic_close),
                contentDescription = removeLabel,
                onClick = onRemove,
                tint = colors.textSecondary,
            )
        } else if (included) {
            Box(
                Modifier
                    .size(32.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .background(colors.success.copy(alpha = 0.12f)),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    painter = painterResource(R.drawable.ic_check),
                    contentDescription = stringResource(R.string.context_source_included),
                    tint = colors.success,
                    modifier = Modifier.size(16.dp),
                )
            }
        }
    }
}

@Composable
private fun levelName(level: ContextLevel): String = stringResource(
    when (level) {
        ContextLevel.Off -> R.string.context_level_off
        ContextLevel.Basic -> R.string.context_level_basic
        ContextLevel.Standard -> R.string.context_level_standard
        ContextLevel.Deep -> R.string.context_level_deep
        ContextLevel.Max -> R.string.context_level_max
    },
)

@Composable
private fun levelDescription(level: ContextLevel): String = when (level) {
    ContextLevel.Off -> stringResource(R.string.context_off_note)
    else -> stringResource(R.string.context_level_budget, level.budget)
}

private const val SELECTED_ALPHA = 0.16f
