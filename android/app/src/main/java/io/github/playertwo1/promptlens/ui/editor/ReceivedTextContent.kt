package io.github.playertwo1.promptlens.ui.editor

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.components.LensCard
import io.github.playertwo1.promptlens.ui.components.LensNote
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.LensSecondaryButton
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/** Trecho do texto recebido mostrado na tela; o texto inteiro é o que será usado. */
private const val RECEIVED_PREVIEW_CHARS = 600

/**
 * Texto recebido por compartilhamento (tela 57). Nada é melhorado aqui: o usuário escolhe onde o texto
 * entra no rascunho. [hasDraft] define o aviso, pois com rascunho vazio o texto já teria entrado.
 */
@Composable
fun ReceivedTextContent(
    text: String,
    onReplace: () -> Unit,
    onAppend: () -> Unit,
    onCancel: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LensTheme.colors
    Column(modifier = modifier.fillMaxWidth()) {
        LensScreenTitle(text = stringResource(R.string.received_title))
        LensCard {
            Text(
                text = if (text.length > RECEIVED_PREVIEW_CHARS) text.take(RECEIVED_PREVIEW_CHARS) + "…" else text,
                style = LensTheme.type.body,
                color = colors.text,
            )
        }
        Spacer(Modifier.height(12.dp))
        LensNote(stringResource(R.string.received_notice))
        Spacer(Modifier.height(16.dp))
        LensPrimaryButton(
            text = stringResource(R.string.received_replace),
            onClick = onReplace,
            icon = R.drawable.ic_check,
        )
        Spacer(Modifier.height(10.dp))
        LensSecondaryButton(
            text = stringResource(R.string.received_append),
            onClick = onAppend,
            icon = R.drawable.ic_file,
        )
        Spacer(Modifier.height(10.dp))
        LensSecondaryButton(
            text = stringResource(R.string.action_cancel),
            onClick = onCancel,
            icon = R.drawable.ic_close,
        )
    }
}
