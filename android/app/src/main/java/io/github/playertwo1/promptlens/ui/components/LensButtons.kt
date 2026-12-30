package io.github.playertwo1.promptlens.ui.components

import androidx.annotation.DrawableRes
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.theme.LensBrand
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
    val interactionSource = remember { MutableInteractionSource() }
    val scale = rememberPressScale(interactionSource, enabled)
    val buttonModifier = modifier
        .defaultMinSize(minHeight = 52.dp)
        .let { if (fillMaxWidth) it.fillMaxWidth() else it }
        .graphicsLayer {
            scaleX = scale
            scaleY = scale
        }
    Button(
        onClick = onClick,
        modifier = buttonModifier,
        enabled = enabled,
        shape = CircleShape,
        contentPadding = ButtonPadding,
        interactionSource = interactionSource,
        colors = ButtonDefaults.buttonColors(
            containerColor = LensBrand.Orange,
            contentColor = LensBrand.Ink,
            disabledContainerColor = colors.divider,
            disabledContentColor = colors.textSecondary,
        ),
    ) {
        ButtonLabel(text = text, icon = icon, tint = if (enabled) LensBrand.Ink else colors.textSecondary)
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
    val interactionSource = remember { MutableInteractionSource() }
    val scale = rememberPressScale(interactionSource, enabled)
    val buttonModifier = modifier
        .defaultMinSize(minHeight = 52.dp)
        .let { if (fillMaxWidth) it.fillMaxWidth() else it }
        .graphicsLayer {
            scaleX = scale
            scaleY = scale
        }
    OutlinedButton(
        onClick = onClick,
        modifier = buttonModifier,
        enabled = enabled,
        shape = CircleShape,
        contentPadding = ButtonPadding,
        interactionSource = interactionSource,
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
private fun rememberPressScale(interactionSource: MutableInteractionSource, enabled: Boolean): Float {
    val pressed by interactionSource.collectIsPressedAsState()
    val reduceMotion = rememberSystemReduceMotion()
    val scale by animateFloatAsState(
        targetValue = if (enabled && pressed && !reduceMotion) LensMotion.PRESS_SCALE else 1f,
        animationSpec = LensMotion.pressScaleSpec(reduceMotion),
        label = "button_press_scale",
    )
    return scale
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
