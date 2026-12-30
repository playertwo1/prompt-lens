package io.github.playertwo1.promptlens.ui.components

import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/**
 * Campo de texto dos formulários: sem moldura, com o texto direto na tela e uma linha embaixo que fica
 * tangerina no foco. [errorText] pinta a linha de erro e é anunciado pelo leitor de tela.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun LensTextField(
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
    label: String? = null,
    placeholder: String? = null,
    errorText: String? = null,
    enabled: Boolean = true,
    singleLine: Boolean = false,
    minLines: Int = 1,
    maxLines: Int = if (singleLine) 1 else Int.MAX_VALUE,
    textStyle: TextStyle = LensTheme.type.body,
    visualTransformation: VisualTransformation = VisualTransformation.None,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
    keyboardActions: KeyboardActions = KeyboardActions.Default,
    leadingIcon: (@Composable () -> Unit)? = null,
    trailingIcon: (@Composable () -> Unit)? = null,
) {
    val colors = LensTheme.colors
    val interactions = remember { MutableInteractionSource() }
    BasicTextField(
        value = value,
        onValueChange = onValueChange,
        modifier = modifier
            .semantics(mergeDescendants = true) { if (errorText != null) error(errorText) }
            .fillMaxWidth()
            .defaultMinSize(minHeight = 56.dp),
        enabled = enabled,
        textStyle = textStyle.copy(color = if (enabled) colors.text else colors.textSecondary),
        cursorBrush = SolidColor(if (errorText == null) colors.accent else colors.error),
        visualTransformation = visualTransformation,
        keyboardOptions = keyboardOptions,
        keyboardActions = keyboardActions,
        interactionSource = interactions,
        singleLine = singleLine,
        minLines = minLines,
        maxLines = maxLines,
        decorationBox = { inner ->
            TextFieldDefaults.DecorationBox(
                value = value,
                innerTextField = inner,
                enabled = enabled,
                singleLine = singleLine,
                visualTransformation = visualTransformation,
                interactionSource = interactions,
                isError = errorText != null,
                label = label?.let { { Text(it) } },
                placeholder = placeholder?.let { { Text(it, style = textStyle) } },
                leadingIcon = leadingIcon,
                trailingIcon = trailingIcon,
                shape = RectangleShape,
                colors = TextFieldDefaults.colors(
                    focusedContainerColor = Color.Transparent,
                    unfocusedContainerColor = Color.Transparent,
                    disabledContainerColor = Color.Transparent,
                    errorContainerColor = Color.Transparent,
                    focusedIndicatorColor = colors.accent,
                    unfocusedIndicatorColor = colors.divider,
                    disabledIndicatorColor = colors.divider,
                    errorIndicatorColor = colors.error,
                    focusedLabelColor = colors.accent,
                    unfocusedLabelColor = colors.textSecondary,
                    disabledLabelColor = colors.textSecondary,
                    errorLabelColor = colors.error,
                    focusedPlaceholderColor = colors.textSecondary,
                    unfocusedPlaceholderColor = colors.textSecondary,
                    disabledPlaceholderColor = colors.textSecondary,
                ),
                contentPadding = PaddingValues(top = if (label == null) 16.dp else 8.dp, bottom = if (label == null) 16.dp else 10.dp),
            )
        },
    )
}
