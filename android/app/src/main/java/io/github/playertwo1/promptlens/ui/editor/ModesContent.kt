package io.github.playertwo1.promptlens.ui.editor

import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.OptimizationTarget
import io.github.playertwo1.promptlens.core.Structure
import io.github.playertwo1.promptlens.core.builtInStructures
import io.github.playertwo1.promptlens.editor.EditorMode
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensListRow
import io.github.playertwo1.promptlens.ui.components.LensSectionTitle
import io.github.playertwo1.promptlens.ui.components.LensTile
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/** Modos de melhoria e estruturas embutidas (tela 04). Escolher aplica na hora; o texto não muda. */
@Composable
fun ModesContent(session: EditorSession) {
    val state by session.state.collectAsStateWithLifecycle()
    val selected = state.draft.mode
    val selectedTarget = state.draft.target
    val selectedStructure = state.draft.structureId
    val colors = LensTheme.colors

    LensScreenTitle(text = stringResource(R.string.modes_title))
    EditorMode.entries.forEachIndexed { index, mode ->
        if (index > 0) LensRowDivider()
        val isSelected = mode == selected
        LensListRow(
            headline = stringResource(mode.titleRes()),
            supporting = stringResource(mode.descriptionRes()),
            leading = { LensTile(icon = mode.iconRes(), tint = colors.text) },
            trailing = {
                if (isSelected) {
                    Icon(
                        painter = painterResource(R.drawable.ic_check),
                        contentDescription = stringResource(R.string.modes_selected_cd),
                        tint = colors.success,
                        modifier = Modifier.size(18.dp),
                    )
                } else {
                    Icon(
                        painter = painterResource(R.drawable.ic_arrow_right),
                        contentDescription = null,
                        tint = colors.textSecondary,
                        modifier = Modifier.size(16.dp),
                    )
                }
            },
            onClick = { session.setMode(mode) },
            // Ícones alinhados à margem da tela, como na referência V2 (tela 04).
            horizontalPadding = 0.dp,
        )
    }

    LensSectionTitle(text = stringResource(R.string.target_mode_title))
    OptimizationTarget.entries.forEachIndexed { index, target ->
        if (index > 0) LensRowDivider()
        val isSelected = target == selectedTarget
        LensListRow(
            headline = stringResource(target.titleRes()),
            supporting = stringResource(target.descriptionRes()),
            leading = { LensTile(icon = target.iconRes(), tint = colors.text) },
            trailing = {
                if (isSelected) {
                    Icon(
                        painter = painterResource(R.drawable.ic_check),
                        contentDescription = stringResource(R.string.modes_selected_cd),
                        tint = colors.success,
                        modifier = Modifier.size(18.dp),
                    )
                } else {
                    Icon(
                        painter = painterResource(R.drawable.ic_arrow_right),
                        contentDescription = null,
                        tint = colors.textSecondary,
                        modifier = Modifier.size(16.dp),
                    )
                }
            },
            onClick = { session.setOptimizationTarget(target) },
            horizontalPadding = 0.dp,
        )
    }

    LensSectionTitle(text = stringResource(R.string.structure_title))
    LensListRow(
        headline = stringResource(R.string.structure_none),
        leading = { LensTile(icon = R.drawable.ic_minus, tint = colors.text) },
        trailing = {
            if (selectedStructure == null) {
                Icon(
                    painter = painterResource(R.drawable.ic_check),
                    contentDescription = stringResource(R.string.modes_selected_cd),
                    tint = colors.success,
                    modifier = Modifier.size(18.dp),
                )
            }
        },
        onClick = { session.setStructure(null) },
        horizontalPadding = 0.dp,
    )
    builtInStructures().forEach { structure ->
        LensRowDivider()
        StructureRow(
            structure = structure,
            selected = structure.id == selectedStructure,
            onClick = { session.setStructure(structure.id) },
        )
    }
    Spacer(Modifier.height(12.dp))
    LensCaption(stringResource(R.string.structure_note))
}

@Composable
private fun StructureRow(structure: Structure, selected: Boolean, onClick: () -> Unit) {
    val colors = LensTheme.colors
    LensListRow(
        headline = structure.label,
        supporting = structure.sections.take(STRUCTURE_PREVIEW_SECTIONS).joinToString(" → "),
        leading = { LensTile(icon = R.drawable.ic_file, tint = colors.text) },
        trailing = {
            if (selected) {
                Icon(
                    painter = painterResource(R.drawable.ic_check),
                    contentDescription = stringResource(R.string.modes_selected_cd),
                    tint = colors.success,
                    modifier = Modifier.size(18.dp),
                )
            } else {
                Icon(
                    painter = painterResource(R.drawable.ic_arrow_right),
                    contentDescription = null,
                    tint = colors.textSecondary,
                    modifier = Modifier.size(16.dp),
                )
            }
        },
        onClick = onClick,
        horizontalPadding = 0.dp,
    )
}

private const val STRUCTURE_PREVIEW_SECTIONS = 3

internal fun EditorMode.titleRes(): Int = when (this) {
    EditorMode.Auto -> R.string.mode_auto
    EditorMode.BugFix -> R.string.mode_bug_fix
    EditorMode.FeatureSpec -> R.string.mode_spec
    EditorMode.Refactor -> R.string.mode_refactor
}

internal fun EditorMode.descriptionRes(): Int = when (this) {
    EditorMode.Auto -> R.string.mode_auto_desc
    EditorMode.BugFix -> R.string.mode_bug_fix_desc
    EditorMode.FeatureSpec -> R.string.mode_spec_desc
    EditorMode.Refactor -> R.string.mode_refactor_desc
}

internal fun EditorMode.iconRes(): Int = when (this) {
    EditorMode.Auto -> R.drawable.ic_spark
    EditorMode.BugFix -> R.drawable.ic_code
    EditorMode.FeatureSpec -> R.drawable.ic_file
    EditorMode.Refactor -> R.drawable.ic_branch
}

internal fun OptimizationTarget.titleRes(): Int = when (this) {
    OptimizationTarget.USER_PROMPT -> R.string.target_user_prompt
    OptimizationTarget.SYSTEM_PROMPT -> R.string.target_system_prompt
}

internal fun OptimizationTarget.descriptionRes(): Int = when (this) {
    OptimizationTarget.USER_PROMPT -> R.string.target_user_prompt_desc
    OptimizationTarget.SYSTEM_PROMPT -> R.string.target_system_prompt_desc
}

internal fun OptimizationTarget.iconRes(): Int = when (this) {
    OptimizationTarget.USER_PROMPT -> R.drawable.ic_spark
    OptimizationTarget.SYSTEM_PROMPT -> R.drawable.ic_code
}
