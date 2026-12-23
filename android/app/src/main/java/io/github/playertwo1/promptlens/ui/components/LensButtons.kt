package io.github.playertwo1.promptlens.ui.components

import androidx.annotation.DrawableRes
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode

private val ButtonPadding = PaddingValues(horizontal = 20.dp, vertical = 12.dp)

@Composable
fun LensPrimaryButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    @DrawableRes icon: Int? = null,
    fillMaxWidth: Boolean = true,
) {
    val colors = LensTheme.colors
    val buttonModifier = modifier
        .defaultMinSize(minHeight = 52.dp)
        .let { if (fillMaxWidth) it.fillMaxWidth() else it }
    Button(
        onClick = onClick,
        modifier = buttonModifier,
        enabled = enabled,
        shape = LensTheme.shapes.control,
        contentPadding = ButtonPadding,
        colors = ButtonDefaults.buttonColors(
            containerColor = colors.accent,
            contentColor = colors.onAccent,
            disabledContainerColor = colors.divider,
            disabledContentColor = colors.textSecondary,
        ),
    ) {
        ButtonLabel(text = text, icon = icon, tint = if (enabled) colors.onAccent else colors.textSecondary)
    }
}

@Composable
fun LensSecondaryButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    @DrawableRes icon: Int? = null,
    fillMaxWidth: Boolean = true,
) {
    val colors = LensTheme.colors
    val buttonModifier = modifier
        .defaultMinSize(minHeight = 52.dp)
        .let { if (fillMaxWidth) it.fillMaxWidth() else it }
    OutlinedButton(
        onClick = onClick,
        modifier = buttonModifier,
        enabled = enabled,
        shape = LensTheme.shapes.control,
        contentPadding = ButtonPadding,
        border = BorderStroke(1.dp, if (enabled) colors.divider else colors.divider.copy(alpha = 0.5f)),
        colors = ButtonDefaults.outlinedButtonColors(
            containerColor = colors.surface,
            contentColor = colors.text,
            disabledContainerColor = colors.surface,
            disabledContentColor = colors.control,
        ),
    ) {
        ButtonLabel(text = text, icon = icon, tint = if (enabled) colors.text else colors.control)
    }
}

@Composable
private fun ButtonLabel(text: String, @DrawableRes icon: Int?, tint: androidx.compose.ui.graphics.Color) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.Center) {
        if (icon != null) {
            Icon(
                painter = painterResource(icon),
                contentDescription = null,
                tint = tint,
                modifier = Modifier.size(20.dp),
            )
            androidx.compose.foundation.layout.Spacer(Modifier.size(8.dp))
        }
        Text(text = text, style = LensTheme.type.action, color = tint)
    }
}

@LensPreviews
@Composable
private fun LensButtonsPreview() {
    PromptLensTheme(mode = ThemeMode.System) {
        Column(
            modifier = Modifier.padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            LensPrimaryButton(text = stringResource(R.string.preview_primary_action), onClick = {}, icon = R.drawable.ic_spark)
            LensPrimaryButton(
                text = stringResource(R.string.preview_primary_action),
                onClick = {},
                enabled = false,
            )
            LensSecondaryButton(text = stringResource(R.string.preview_secondary_action), onClick = {})
        }
    }
}
