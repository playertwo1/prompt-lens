package io.github.playertwo1.promptlens.ui.editor

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.SwarmTemplateId
import io.github.playertwo1.promptlens.swarm.SwarmSelectionMode
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensFilterChip
import io.github.playertwo1.promptlens.ui.components.LensMotion
import io.github.playertwo1.promptlens.ui.components.rememberSystemReduceMotion
import io.github.playertwo1.promptlens.ui.swarm.SwarmTemplateChips
import io.github.playertwo1.promptlens.ui.swarm.toggled

/** Seletor compacto de Enxame do Melhorar. Independe do seletor de Skills e pode ser usado junto com ele. */
@Composable
internal fun EditorSwarmSelector(selection: SwarmSelectionMode, onSelect: (SwarmSelectionMode) -> Unit) {
    // Ao trocar entre Manual e Combinado, a escolha atual é o ponto de partida.
    val current = when (selection) {
        is SwarmSelectionMode.Manual -> selection.templateId
        is SwarmSelectionMode.Combined -> selection.templateIds.firstOrNull()
        SwarmSelectionMode.Off, SwarmSelectionMode.Auto -> null
    } ?: SwarmTemplateId.SwarmParallelImpl
    val reduceMotion = rememberSystemReduceMotion()
    val contentSpec = remember(reduceMotion) { LensMotion.contentSizeSpec(reduceMotion) }
    Column(
        modifier = Modifier.animateContentSize(animationSpec = contentSpec),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        LensCaption(stringResource(R.string.swarm_dynamic_label))
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            LensFilterChip(
                label = stringResource(R.string.skills_mode_off),
                selected = selection == SwarmSelectionMode.Off,
                onClick = { onSelect(SwarmSelectionMode.Off) },
                modifier = Modifier.testTag("editor_swarm_off"),
            )
            LensFilterChip(
                label = stringResource(R.string.skills_mode_manual),
                selected = selection is SwarmSelectionMode.Manual,
                onClick = { onSelect(SwarmSelectionMode.Manual(current)) },
                modifier = Modifier.testTag("editor_swarm_manual"),
            )
            LensFilterChip(
                label = stringResource(R.string.skills_mode_combined),
                selected = selection is SwarmSelectionMode.Combined,
                onClick = { if (selection !is SwarmSelectionMode.Combined) onSelect(SwarmSelectionMode.Combined(listOf(current))) },
                modifier = Modifier.testTag("editor_swarm_combined"),
            )
            LensFilterChip(
                label = stringResource(R.string.skills_mode_auto),
                selected = selection == SwarmSelectionMode.Auto,
                onClick = { onSelect(SwarmSelectionMode.Auto) },
                modifier = Modifier.testTag("editor_swarm_auto"),
            )
        }
        when (selection) {
            SwarmSelectionMode.Off -> Unit
            SwarmSelectionMode.Auto -> LensCaption(stringResource(R.string.swarm_dynamic_auto_hint))
            is SwarmSelectionMode.Manual -> SwarmTemplateChips(
                selected = listOf(selection.templateId),
                onClick = { onSelect(SwarmSelectionMode.Manual(it)) },
            )
            is SwarmSelectionMode.Combined -> {
                SwarmTemplateChips(
                    selected = selection.templateIds,
                    onClick = { onSelect(SwarmSelectionMode.Combined(selection.templateIds.toggled(it))) },
                )
                if (selection.templateIds.isEmpty()) LensCaption(stringResource(R.string.swarm_unavailable))
            }
        }
    }
}
