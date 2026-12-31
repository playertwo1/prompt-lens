package io.github.playertwo1.promptlens.ui.components

import androidx.annotation.DrawableRes
import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode

/**
 * Chip de contexto. Com [onRemove] mostra um botão de remoção de 48 dp com [removeContentDescription].
 */
@Composable
fun LensChip(
    label: String,
    modifier: Modifier = Modifier,
    onRemove: (() -> Unit)? = null,
    removeContentDescription: String = "",
    @DrawableRes icon: Int? = null,
) {
    if (onRemove != null) {
        require(removeContentDescription.isNotBlank()) { "Chip removível precisa de removeContentDescription" }
    }
    val colors = LensTheme.colors
    val shape = CircleShape
    Row(
        modifier = modifier
            .defaultMinSize(minHeight = 48.dp)
            .clip(shape)
            .background(colors.surface)
            .border(1.dp, colors.divider, shape)
            .padding(start = 12.dp, end = if (onRemove != null) 0.dp else 12.dp)
            // O botão de remover já tem 48 dp de altura.
            .padding(vertical = if (onRemove != null) 0.dp else 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) {
            Icon(painter = painterResource(icon), contentDescription = null, tint = colors.text, modifier = Modifier.size(18.dp))
            Spacer(Modifier.width(8.dp))
        }
        Text(
            text = label,
            style = LensTheme.type.caption,
            fontWeight = FontWeight.SemiBold,
            color = colors.text,
        )
        if (onRemove != null) {
            LensIconButton(
                painter = painterResource(R.drawable.ic_close),
                contentDescription = removeContentDescription,
                onClick = onRemove,
                tint = colors.textSecondary,
            )
        }
    }
}

/** Chip de filtro: escolhido fica em tangerina translúcido e é anunciado como selecionado. */
@Composable
fun LensFilterChip(
    label: String,
    selected: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    @DrawableRes icon: Int? = null,
) {
    val colors = LensTheme.colors
    val shape = CircleShape
    val colorSpec = LensMotion.colorSpec(rememberSystemReduceMotion())
    val interactionSource = remember { MutableInteractionSource() }
    val scale = rememberPressScale(interactionSource)
    val content by animateColorAsState(
        targetValue = if (selected) colors.accent else colors.text,
        animationSpec = colorSpec,
        label = "chip_content_color",
    )
    val bgColor by animateColorAsState(
        targetValue = if (selected) colors.accent.copy(alpha = 0.16f) else colors.surface,
        animationSpec = colorSpec,
        label = "chip_bg_color",
    )
    val borderColor by animateColorAsState(
        targetValue = if (selected) colors.accent.copy(alpha = 0.5f) else colors.divider,
        animationSpec = colorSpec,
        label = "chip_border_color",
    )
    Row(
        modifier = modifier
            .defaultMinSize(minHeight = 48.dp)
            .graphicsLayer {
                scaleX = scale
                scaleY = scale
            }
            .clip(shape)
            .background(bgColor)
            .border(1.dp, borderColor, shape)
            .selectable(
                selected = selected,
                interactionSource = interactionSource,
                indication = LocalIndication.current,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (icon != null) {
            Icon(painter = painterResource(icon), contentDescription = null, tint = content, modifier = Modifier.size(18.dp))
        }
        Text(
            text = label,
            style = LensTheme.type.action,
            color = content,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@LensPreviews
@Composable
private fun LensChipPreview() {
    PromptLensTheme(mode = ThemeMode.System) {
        Row(
            modifier = Modifier.padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            LensChip(label = stringResource(R.string.preview_chip_label))
            LensChip(
                label = stringResource(R.string.preview_chip_label),
                onRemove = {},
                removeContentDescription = stringResource(R.string.preview_chip_remove),
            )
        }
    }
}
