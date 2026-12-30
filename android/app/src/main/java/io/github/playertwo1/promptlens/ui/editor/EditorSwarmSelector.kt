package io.github.playertwo1.promptlens.ui.editor

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.SwarmTemplateId
import io.github.playertwo1.promptlens.swarm.SwarmSelectionMode
import io.github.playertwo1.promptlens.ui.components.IrisMark
import io.github.playertwo1.promptlens.ui.components.IrisOption
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensIrisSelector
import io.github.playertwo1.promptlens.ui.components.LensMotion
import io.github.playertwo1.promptlens.ui.components.rememberSystemReduceMotion
import io.github.playertwo1.promptlens.ui.swarm.SwarmTemplateList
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
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        LensIrisSelector(
            options = listOf(
                IrisOption(
                    label = stringResource(R.string.skills_mode_off),
                    mark = IrisMark.Closed,
                    selected = selection == SwarmSelectionMode.Off,
                    testTag = "editor_swarm_off",
                    onClick = { onSelect(SwarmSelectionMode.Off) },
                ),
                IrisOption(
                    label = stringResource(R.string.skills_mode_manual),
                    mark = IrisMark.One,
                    selected = selection is SwarmSelectionMode.Manual,
                    testTag = "editor_swarm_manual",
                    onClick = { onSelect(SwarmSelectionMode.Manual(current)) },
                ),
                IrisOption(
                    label = stringResource(R.string.skills_mode_combined),
                    mark = IrisMark.Some,
                    selected = selection is SwarmSelectionMode.Combined,
                    testTag = "editor_swarm_combined",
                    onClick = { if (selection !is SwarmSelectionMode.Combined) onSelect(SwarmSelectionMode.Combined(listOf(current))) },
                ),
                IrisOption(
                    label = stringResource(R.string.skills_mode_auto),
                    mark = IrisMark.All,
                    selected = selection == SwarmSelectionMode.Auto,
                    testTag = "editor_swarm_auto",
                    onClick = { onSelect(SwarmSelectionMode.Auto) },
                ),
            ),
        )
        when (selection) {
            SwarmSelectionMode.Off -> Unit
            SwarmSelectionMode.Auto -> LensCaption(stringResource(R.string.swarm_dynamic_auto_hint))
            is SwarmSelectionMode.Manual -> SwarmTemplateList(
                selected = listOf(selection.templateId),
                onClick = { onSelect(SwarmSelectionMode.Manual(it)) },
            )
            is SwarmSelectionMode.Combined -> {
                SwarmTemplateList(
                    selected = selection.templateIds,
                    onClick = { onSelect(SwarmSelectionMode.Combined(selection.templateIds.toggled(it))) },
                )
                if (selection.templateIds.isEmpty()) LensCaption(stringResource(R.string.swarm_unavailable))
            }
        }
    }
}
