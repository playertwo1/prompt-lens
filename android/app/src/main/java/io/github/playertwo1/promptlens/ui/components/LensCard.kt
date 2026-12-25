package io.github.playertwo1.promptlens.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode

/** Cartão de superfície com contorno de divisória. O conteúdo decide a ação; o cartão não é clicável. */
@Composable
fun LensCard(
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    val colors = LensTheme.colors
    val shape = LensTheme.shapes.panel
    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.divider, shape)
            .padding(16.dp),
        content = content,
    )
}

@LensPreviews
@Composable
private fun LensCardPreview() {
    PromptLensTheme(mode = ThemeMode.System) {
        LensCard(modifier = Modifier.padding(16.dp)) {
            Text(
                text = stringResource(R.string.preview_card_body),
                style = LensTheme.type.body,
                color = LensTheme.colors.text,
            )
        }
    }
}
