package io.github.playertwo1.promptlens.ui.library

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.components.LensPreviews
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode

/**
 * Seletor dedicado de slot de atalho do prompt rápido: "Sem slot" na linha superior em largura
 * total e grade 4x2 para os slots 1..8, mantendo todas as 9 opções visíveis em 3 linhas sem
 * rolagem horizontal em qualquer escala de fonte.
 */
@Composable
internal fun PromptSlotPicker(
    selectedSlot: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val colors = LensTheme.colors
    val shape = LensTheme.shapes.control
    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.navigation)
            .border(1.dp, colors.divider, shape)
            .padding(4.dp)
            .selectableGroup(),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        SlotOption(
            label = stringResource(R.string.prompt_slot_none),
            description = null,
            selected = selectedSlot == 0,
            enabled = enabled,
            maxLines = 2,
            modifier = Modifier.fillMaxWidth(),
            onClick = { onSelect(0) },
        )
        PROMPT_SLOT_GRID_ROWS.forEach { rowSlots ->
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                rowSlots.forEach { slot ->
                    SlotOption(
                        label = slot.toString(),
                        description = stringResource(R.string.quick_slot_label, slot),
                        selected = selectedSlot == slot,
                        enabled = enabled,
                        maxLines = 1,
                        modifier = Modifier.weight(1f),
                        onClick = { onSelect(slot) },
                    )
                }
            }
        }
    }
}

@Composable
private fun SlotOption(
    label: String,
    description: String?,
    selected: Boolean,
    enabled: Boolean,
    maxLines: Int,
    modifier: Modifier,
    onClick: () -> Unit,
) {
    val colors = LensTheme.colors
    val shape = LensTheme.shapes.control
    val textColor: Color = when {
        !enabled -> colors.control
        selected -> colors.accent
        else -> colors.textSecondary
    }
    Box(
        modifier = modifier
            .defaultMinSize(minHeight = SlotOptionMinHeight)
            .clip(shape)
            .background(if (selected) colors.accent.copy(alpha = SELECTED_ALPHA) else Color.Transparent)
            .selectable(selected = selected, enabled = enabled, role = Role.RadioButton, onClick = onClick)
            .then(
                if (description != null) Modifier.semantics { contentDescription = description } else Modifier,
            )
            .padding(horizontal = 6.dp, vertical = 6.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            fontSize = 14.sp,
            lineHeight = 20.sp,
            fontWeight = if (selected) FontWeight.Bold else FontWeight.SemiBold,
            color = textColor,
            textAlign = TextAlign.Center,
            maxLines = maxLines,
            softWrap = maxLines > 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

private val SlotOptionMinHeight = 48.dp
private const val SELECTED_ALPHA = 0.16f

@LensPreviews
@Composable
private fun PromptSlotPickerPreview() {
    PromptLensTheme(mode = ThemeMode.System) {
        Box(modifier = Modifier.padding(16.dp)) {
            PromptSlotPicker(selectedSlot = 7, onSelect = {})
        }
    }
}
