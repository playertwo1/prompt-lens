package io.github.playertwo1.promptlens.ui.components

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode

/**
 * Linha de lista com título, legenda opcional e slots de início e fim.
 * Com [onClick] a linha inteira vira um botão de 56 dp de altura mínima.
 */
@Composable
fun LensListRow(
    headline: String,
    modifier: Modifier = Modifier,
    supporting: String? = null,
    leading: (@Composable () -> Unit)? = null,
    trailing: (@Composable () -> Unit)? = null,
    onClick: (() -> Unit)? = null,
    /** Margem horizontal do conteúdo. Listas dentro de telas com margem própria usam 0 para alinhar os ícones. */
    horizontalPadding: Dp = 16.dp,
) {
    val colors = LensTheme.colors
    val clickModifier = if (onClick != null) {
        Modifier.clickable(role = Role.Button, onClick = onClick)
    } else {
        Modifier
    }
    Row(
        modifier = modifier
            .fillMaxWidth()
            .defaultMinSize(minHeight = 56.dp)
            .then(clickModifier)
            .padding(horizontal = horizontalPadding, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        leading?.invoke()
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = headline,
                style = LensTheme.type.action,
                color = colors.text,
            )
            if (supporting != null) {
                Text(
                    text = supporting,
                    style = LensTheme.type.caption,
                    color = colors.textSecondary,
                )
            }
        }
        trailing?.invoke()
    }
}

@LensPreviews
@Composable
private fun LensListRowPreview() {
    PromptLensTheme(mode = ThemeMode.System) {
        LensListRow(
            headline = stringResource(R.string.preview_list_headline),
            supporting = stringResource(R.string.preview_list_supporting),
            onClick = {},
        )
    }
}
