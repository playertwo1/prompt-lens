package io.github.playertwo1.promptlens.ui.components

import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode

/**
 * Botão só com ícone. [contentDescription] é obrigatório e vira o nome acessível do alvo.
 * O alvo tem no mínimo 48 dp, mesmo quando o desenho do ícone é menor.
 */
@Composable
fun LensIconButton(
    painter: Painter,
    contentDescription: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    tint: Color = LensTheme.colors.text,
) {
    require(contentDescription.isNotBlank()) { "LensIconButton precisa de contentDescription" }
    IconButton(
        onClick = onClick,
        modifier = modifier.defaultMinSize(minWidth = 48.dp, minHeight = 48.dp),
        enabled = enabled,
    ) {
        Icon(
            painter = painter,
            contentDescription = contentDescription,
            tint = if (enabled) tint else LensTheme.colors.control,
            modifier = Modifier.size(24.dp),
        )
    }
}

@LensPreviews
@Composable
private fun LensIconButtonPreview() {
    PromptLensTheme(mode = ThemeMode.System) {
        Row(
            modifier = Modifier.padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            LensIconButton(
                painter = painterResource(R.drawable.ic_close),
                contentDescription = stringResource(R.string.preview_icon_close),
                onClick = {},
            )
            LensIconButton(
                painter = painterResource(R.drawable.ic_close),
                contentDescription = stringResource(R.string.preview_icon_close),
                onClick = {},
                enabled = false,
            )
        }
    }
}
