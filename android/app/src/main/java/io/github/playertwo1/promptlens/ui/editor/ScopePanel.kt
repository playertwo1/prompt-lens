package io.github.playertwo1.promptlens.ui.editor

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.DiffLine
import io.github.playertwo1.promptlens.core.DiffLineKind
import io.github.playertwo1.promptlens.core.ScopeMode
import io.github.playertwo1.promptlens.core.ScopeParts
import io.github.playertwo1.promptlens.core.applyScopeWithParts
import io.github.playertwo1.promptlens.core.detectScopeMode
import io.github.playertwo1.promptlens.core.diffLines
import io.github.playertwo1.promptlens.core.isShortContinuation
import io.github.playertwo1.promptlens.core.splitScope
import io.github.playertwo1.promptlens.core.stripScope
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.components.LensSegmented
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private data class ComputedScopePreview(
    val baseText: String,
    val parts: ScopeParts,
    val isContinuation: Boolean,
    val previewText: String,
    val diff: List<DiffLine>,
)

/**
 * Painel de prévia do controle de amplitude (S26). Mostra os quatro modos, requisitos/limites/sugestões
 * separados e a diferença contra o rascunho atual sem alterar o texto até a confirmação.
 */
@Composable
internal fun ScopePreviewPanel(
    draftText: String,
    localeTag: String,
    onApply: (ScopeMode) -> Unit,
    onOriginal: () -> Unit,
    onCancel: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LensTheme.colors
    var selectedMode by rememberSaveable(draftText) {
        mutableStateOf(detectScopeMode(draftText) ?: ScopeMode.ESSENCIAL)
    }
    val modes = ScopeMode.entries
    val modeLabels = listOf(
        stringResource(R.string.scope_mode_essential),
        stringResource(R.string.scope_mode_balanced),
        stringResource(R.string.scope_mode_expanded),
        stringResource(R.string.scope_mode_free),
    )
    val computed by produceState(
        initialValue = ComputedScopePreview(
            baseText = draftText,
            parts = ScopeParts(emptyList(), emptyList(), emptyList()),
            isContinuation = false,
            previewText = draftText,
            diff = emptyList(),
        ),
        key1 = draftText,
        key2 = selectedMode,
        key3 = localeTag,
    ) {
        value = withContext(Dispatchers.Default) {
            val baseText = stripScope(draftText)
            val parts = splitScope(baseText)
            val isContinuation = isShortContinuation(baseText)
            val previewText = applyScopeWithParts(
                base = baseText,
                parts = parts,
                mode = selectedMode,
                defaultLang = localeTag,
                isContinuation = isContinuation,
            )
            val diff = diffLines(before = draftText, after = previewText)
            ComputedScopePreview(
                baseText = baseText,
                parts = parts,
                isContinuation = isContinuation,
                previewText = previewText,
                diff = diff,
            )
        }
    }
    val canApply = computed.previewText != draftText
    val canRestoreOriginal = computed.baseText != draftText

    LensCard(modifier = modifier.fillMaxWidth().testTag("scope_panel")) {
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(
                text = stringResource(R.string.scope_panel_title),
                style = LensTheme.type.action,
                color = colors.text,
                modifier = Modifier.semantics { heading() },
            )
            LensSegmented(
                options = modeLabels,
                selectedIndex = modes.indexOf(selectedMode),
                onSelect = { selectedMode = modes[it] },
                wrap = true,
            )
            LensCaption(text = stringResource(selectedMode.descriptionRes()))
            if (computed.isContinuation) {
                LensNote(text = stringResource(R.string.scope_short_continuation_note))
            }
            ScopePartList(
                title = stringResource(R.string.scope_requirements_title),
                items = computed.parts.requirements,
                tag = "scope_requirements",
            )
            ScopePartList(
                title = stringResource(R.string.scope_exclusions_title),
                items = computed.parts.exclusions,
                tag = "scope_exclusions",
            )
            ScopePartList(
                title = stringResource(R.string.scope_suggestions_title),
                items = computed.parts.suggestions,
                tag = "scope_suggestions",
            )
            ScopeDiffBlock(lines = computed.diff)
            LensPrimaryButton(
                text = stringResource(R.string.scope_apply),
                onClick = { onApply(selectedMode) },
                enabled = canApply,
                modifier = Modifier.testTag("scope_apply"),
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                LensSecondaryButton(
                    text = stringResource(R.string.scope_original),
                    onClick = onOriginal,
                    enabled = canRestoreOriginal,
                    fillMaxWidth = false,
                    modifier = Modifier.weight(1f).testTag("scope_original"),
                )
                TextButton(
                    onClick = onCancel,
                    modifier = Modifier
                        .defaultMinSize(minWidth = 48.dp, minHeight = 48.dp)
                        .testTag("scope_cancel"),
                ) {
                    Text(
                        text = stringResource(R.string.action_cancel),
                        style = LensTheme.type.caption,
                        color = colors.textSecondary,
                    )
                }
            }
        }
    }
}

@Composable
private fun ScopePartList(
    title: String,
    items: List<String>,
    tag: String,
) {
    val colors = LensTheme.colors
    Column(
        modifier = Modifier.fillMaxWidth().testTag(tag),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        Text(
            text = title,
            style = LensTheme.type.caption,
            fontWeight = FontWeight.SemiBold,
            color = colors.text,
        )
        if (items.isEmpty()) {
            LensCaption(text = stringResource(R.string.scope_section_empty))
        } else {
            items.forEach { item ->
                Text(
                    text = "• $item",
                    style = LensTheme.type.body,
                    color = colors.textSecondary,
                )
            }
        }
    }
}

@Composable
private fun ScopeDiffBlock(lines: List<DiffLine>) {
    val colors = LensTheme.colors
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(colors.background, LensTheme.shapes.control)
            .padding(8.dp)
            .testTag("scope_diff"),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        LensCaption(
            text = stringResource(R.string.scope_diff_title),
            modifier = Modifier.padding(bottom = 4.dp),
        )
        LazyColumn(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(max = 240.dp),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            itemsIndexed(lines, key = { index, line -> "$index:${line.kind}" }) { _, line ->
                ScopeDiffRow(line = line)
            }
        }
    }
}

@Composable
private fun ScopeDiffRow(line: DiffLine) {
    val colors = LensTheme.colors
    val prefix = when (line.kind) {
        DiffLineKind.REMOVED -> "- "
        DiffLineKind.ADDED -> "+ "
        DiffLineKind.UNCHANGED -> "  "
    }
    val textColor = when (line.kind) {
        DiffLineKind.REMOVED -> colors.error
        DiffLineKind.ADDED -> colors.success
        DiffLineKind.UNCHANGED -> colors.text
    }
    val bgColor = when (line.kind) {
        DiffLineKind.REMOVED -> colors.error.copy(alpha = 0.12f)
        DiffLineKind.ADDED -> colors.success.copy(alpha = 0.12f)
        DiffLineKind.UNCHANGED -> colors.background
    }
    val description = when (line.kind) {
        DiffLineKind.REMOVED -> stringResource(R.string.diff_removed, line.text)
        DiffLineKind.ADDED -> stringResource(R.string.diff_added, line.text)
        DiffLineKind.UNCHANGED -> line.text
    }
    Text(
        text = "$prefix${line.text}",
        style = LensTheme.type.code,
        color = textColor,
        modifier = Modifier
            .fillMaxWidth()
            .background(bgColor, RoundedCornerShape(4.dp))
            .padding(horizontal = 6.dp, vertical = 2.dp)
            .semantics { contentDescription = description },
    )
}

private fun ScopeMode.descriptionRes(): Int = when (this) {
    ScopeMode.ESSENCIAL -> R.string.scope_mode_essential_desc
    ScopeMode.EQUILIBRADO -> R.string.scope_mode_balanced_desc
    ScopeMode.EXPANDIDO -> R.string.scope_mode_expanded_desc
    ScopeMode.LIVRE -> R.string.scope_mode_free_desc
}
