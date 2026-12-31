package io.github.playertwo1.promptlens.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/** Texto que a IA já escreveu numa geração em andamento. Só leitura; some quando o resultado chega. */
@Composable
fun PartialText(text: String, modifier: Modifier = Modifier) {
    Column(modifier = modifier.fillMaxWidth().testTag("partial_text"), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        LensCaption(stringResource(R.string.running_writing, text.length))
        LensCard {
            Text(text = text, style = LensTheme.type.body, color = LensTheme.colors.text)
        }
    }
}
