package io.github.playertwo1.promptlens.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode

/**
 * Campo de edição de prompt com contorno tangerina no foco.
 * [chips] fica numa linha acima do rodapé; [footer] à esquerda e [trailing] à direita do rodapé.
 * [counter] aparece à direita da linha de chips. [framed] falso tira a moldura: o texto fica direto na tela.
 */
@Composable
fun LensEditorField(
    state: TextFieldState,
    placeholder: String,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    isError: Boolean = false,
    minHeight: androidx.compose.ui.unit.Dp = 120.dp,
    counter: String? = null,
    chips: (@Composable RowScope.() -> Unit)? = null,
    footer: (@Composable RowScope.() -> Unit)? = null,
    trailing: (@Composable RowScope.() -> Unit)? = null,
    fieldDescription: String = placeholder,
    framed: Boolean = true,
) {
    val colors = LensTheme.colors
    val type = LensTheme.type
    val shape = LensTheme.shapes.editor
    var focused by remember { mutableStateOf(false) }
    val borderColor = when {
        !enabled -> colors.divider
        isError -> colors.error
        focused -> colors.accent
        else -> colors.divider
    }
    Column(
        modifier = modifier
            .fillMaxWidth()
            .then(
                if (framed) {
                    Modifier
                        .clip(shape)
                        .background(colors.surface)
                        .border(if (focused) 2.dp else 1.dp, borderColor, shape)
                        .padding(start = 16.dp, top = 16.dp, end = 16.dp, bottom = 8.dp)
                } else {
                    Modifier
                },
            ),
    ) {
        BasicTextField(
            state = state,
            enabled = enabled,
            textStyle = type.editor.copy(color = if (enabled) colors.text else colors.textSecondary),
            cursorBrush = SolidColor(colors.accent),
            modifier = Modifier
                .fillMaxWidth()
                .defaultMinSize(minHeight = minHeight)
                .semantics { contentDescription = fieldDescription }
                .onFocusChanged { focused = it.isFocused },
            decorator = { innerTextField ->
                if (state.text.isEmpty()) {
                    Text(text = placeholder, style = type.editor, color = colors.textSecondary)
                }
                innerTextField()
            },
        )
        if (counter != null || chips != null) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                chips?.invoke(this)
                Spacer(Modifier.weight(1f))
                if (counter != null) {
                    Text(
                        text = counter,
                        style = type.caption,
                        fontWeight = FontWeight.SemiBold,
                        color = if (isError) colors.error else colors.textSecondary,
                    )
                }
            }
        }
        // Divisória entre o conteúdo (texto, chips, contador) e a barra de ferramentas (referência V2).
        HorizontalDivider(
            modifier = Modifier.padding(top = if (counter != null || chips != null) 8.dp else 0.dp),
            color = if (framed || !focused) colors.divider else colors.accent,
            thickness = 1.dp,
        )
        if (footer != null || trailing != null) {
            Row(
                modifier = Modifier.fillMaxWidth().height(48.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                footer?.invoke(this)
                Spacer(Modifier.weight(1f))
                trailing?.invoke(this)
            }
        }
    }
}

@LensPreviews
@Composable
private fun LensEditorFieldPreview() {
    PromptLensTheme(mode = ThemeMode.System) {
        LensEditorField(
            state = rememberTextFieldState(),
            placeholder = stringResource(R.string.preview_placeholder),
            counter = stringResource(R.string.preview_editor_counter),
            modifier = Modifier.padding(16.dp),
        )
    }
}
