package io.github.playertwo1.promptlens.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode

/**
 * Chip de contexto. Com [onRemove] mostra um botão de remoção de 48 dp com [removeContentDescription].
 */
@Composable
fun LensChip(
    label: String,
    modifier: Modifier = Modifier,
    onRemove: (() -> Unit)? = null,
    removeContentDescription: String = "",
) {
    if (onRemove != null) {
        require(removeContentDescription.isNotBlank()) { "Chip removível precisa de removeContentDescription" }
    }
    val colors = LensTheme.colors
    val shape = LensTheme.shapes.control
    Row(
        modifier = modifier
            .defaultMinSize(minHeight = 48.dp)
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.divider, shape)
            .padding(start = 12.dp, end = if (onRemove != null) 0.dp else 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = label,
            style = LensTheme.type.caption,
            fontWeight = FontWeight.SemiBold,
            color = colors.text,
        )
        if (onRemove != null) {
            LensIconButton(
                painter = painterResource(R.drawable.ic_close),
                contentDescription = removeContentDescription,
                onClick = onRemove,
                tint = colors.textSecondary,
            )
        }
    }
}

@LensPreviews
@Composable
private fun LensChipPreview() {
    PromptLensTheme(mode = ThemeMode.System) {
        Row(
            modifier = Modifier.padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            LensChip(label = stringResource(R.string.preview_chip_label))
            LensChip(
                label = stringResource(R.string.preview_chip_label),
                onRemove = {},
                removeContentDescription = stringResource(R.string.preview_chip_remove),
            )
        }
    }
}
