package io.github.playertwo1.promptlens.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode

/**
 * Campo de uma linha compartilhado para busca e segredos (tokens GitHub e chaves de API).
 * Quando [secret] é verdadeiro, o valor fica mascarado por padrão, oferece botão acessível
 * de mostrar/ocultar de 48 dp apenas em memória ([remember]) e volta ao estado mascarado
 * automaticamente quando o campo é limpo após o envio.
 */
@Composable
fun LineField(
    value: String,
    onChange: (String) -> Unit,
    label: String,
    modifier: Modifier = Modifier,
    secret: Boolean = false,
    enabled: Boolean = true,
    onDone: (() -> Unit)? = null,
) {
    val colors = LensTheme.colors
    // Visibilidade vive apenas na memória da tela; nunca entra em estado salvo.
    var visible by remember { mutableStateOf(false) }

    LaunchedEffect(value.isEmpty()) {
        if (value.isEmpty()) {
            visible = false
        }
    }

    OutlinedTextField(
        value = value,
        onValueChange = onChange,
        modifier = modifier.fillMaxWidth(),
        enabled = enabled,
        placeholder = { Text(label, style = LensTheme.type.body, color = colors.textSecondary) },
        textStyle = LensTheme.type.body,
        singleLine = true,
        visualTransformation = if (secret && !visible) PasswordVisualTransformation() else VisualTransformation.None,
        keyboardOptions = KeyboardOptions(
            capitalization = KeyboardCapitalization.None,
            autoCorrectEnabled = false,
            keyboardType = if (secret) KeyboardType.Password else KeyboardType.Text,
            imeAction = ImeAction.Done,
        ),
        keyboardActions = if (onDone != null) {
            KeyboardActions(onDone = { onDone() })
        } else {
            KeyboardActions.Default
        },
        trailingIcon = if (secret) {
            {
                IconButton(
                    onClick = { visible = !visible },
                    enabled = enabled,
                    modifier = Modifier.defaultMinSize(minWidth = 48.dp, minHeight = 48.dp),
                ) {
                    Icon(
                        painter = painterResource(R.drawable.ic_eye),
                        contentDescription = stringResource(
                            if (visible) R.string.github_token_hide_cd else R.string.github_token_show_cd,
                        ),
                        tint = if (visible) colors.accent else colors.textSecondary,
                    )
                }
            }
        } else {
            null
        },
        shape = LensTheme.shapes.control,
        colors = OutlinedTextFieldDefaults.colors(
            focusedTextColor = colors.text,
            unfocusedTextColor = colors.text,
            focusedBorderColor = colors.accent,
            unfocusedBorderColor = colors.divider,
            cursorColor = colors.accent,
        ),
    )
}

@LensPreviews
@Composable
private fun LineFieldPreview() {
    PromptLensTheme(mode = ThemeMode.System) {
        Column(
            modifier = Modifier.padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            LineField(
                value = "",
                onChange = {},
                label = stringResource(R.string.gh_repos_search),
            )
            LineField(
                value = "ghp_example",
                onChange = {},
                label = stringResource(R.string.gh_token_label),
                secret = true,
            )
        }
    }
}
