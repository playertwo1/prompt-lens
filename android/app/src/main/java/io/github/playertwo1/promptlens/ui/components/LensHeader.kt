package io.github.playertwo1.promptlens.ui.components

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode

/** Cabeçalho da raiz: marca, nome e ações globais. O histórico ainda não existe e fica desabilitado. */
@Composable
fun LensBrandHeader(
    onOpenSettings: () -> Unit,
    modifier: Modifier = Modifier,
) {
    // Histórico ainda não existe: aparece desabilitado com o motivo no nome acessível.
    val colors = LensTheme.colors
    Row(
        modifier = modifier
            .fillMaxWidth()
            .height(56.dp)
            .padding(start = 10.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Image(
            painter = painterResource(R.drawable.ic_brand),
            contentDescription = null,
            modifier = Modifier
                .padding(start = 6.dp, end = 7.dp)
                .size(40.dp)
                .clip(RoundedCornerShape(12.dp)),
        )
        Text(
            text = stringResource(R.string.app_name),
            style = LensTheme.type.appName,
            color = colors.text,
            modifier = Modifier.weight(1f),
        )
        LensIconButton(
            painter = painterResource(R.drawable.ic_clock),
            contentDescription = stringResource(R.string.history_unavailable_cd),
            onClick = {},
            enabled = false,
        )
        LensIconButton(
            painter = painterResource(R.drawable.ic_nav_settings),
            contentDescription = stringResource(R.string.action_open_settings),
            onClick = onOpenSettings,
            tint = colors.text,
        )
    }
}

/** Cabeçalho de tela empilhada: voltar, nome da área e ações. [onBack] sempre volta uma tela. */
@Composable
fun LensSubHeader(
    title: String,
    onBack: () -> Unit,
    onOpenSettings: () -> Unit,
    modifier: Modifier = Modifier,
    backDescription: String = stringResource(R.string.action_back),
) {
    val colors = LensTheme.colors
    Row(
        modifier = modifier
            .fillMaxWidth()
            .height(56.dp)
            .padding(start = 6.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LensIconButton(
            painter = painterResource(R.drawable.ic_back),
            contentDescription = backDescription,
            onClick = onBack,
            tint = colors.text,
        )
        Text(
            text = title,
            style = LensTheme.type.action,
            color = colors.textSecondary,
            modifier = Modifier.weight(1f).padding(start = 2.dp),
            maxLines = 1,
        )
        LensIconButton(
            painter = painterResource(R.drawable.ic_nav_settings),
            contentDescription = stringResource(R.string.action_open_settings),
            onClick = onOpenSettings,
            tint = colors.text,
        )
    }
}

@LensPreviews
@Composable
private fun LensBrandHeaderPreview() {
    PromptLensTheme(mode = ThemeMode.System) {
        LensBrandHeader(onOpenSettings = {})
    }
}
