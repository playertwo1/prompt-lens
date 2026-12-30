package io.github.playertwo1.promptlens.ui.components

import androidx.annotation.DrawableRes
import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode

/**
 * Seletor segmentado de opções exclusivas. Com fonte normal, as opções dividem a largura; se não
 * couberem, rolam na horizontal. Com fonte ampliada, as opções viram uma grade de duas colunas com
 * rótulos que quebram linha, para nenhuma palavra ser cortada (por exemplo, "Refatorar" a 200%).
 */
@Composable
fun LensSegmented(
    options: List<String>,
    selectedIndex: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    @DrawableRes icons: List<Int?> = emptyList(),
    wrap: Boolean = false,
    optionTags: List<String> = emptyList(),
    /** Largura mínima por opção para dividir a linha; rótulos curtos podem usar menos. */
    minSegment: Dp = MinEqualSegment,
) {
    val colors = LensTheme.colors
    val shape = LensTheme.shapes.control
    BoxWithConstraints(modifier = modifier.fillMaxWidth()) {
        val largeFont = LocalConfiguration.current.fontScale >= LARGE_FONT_SCALE
        val fitsEqually = !largeFont && !wrap && (maxWidth - 8.dp - 4.dp * (options.size - 1)) / options.size >= minSegment
        val scrollState = rememberScrollState()
        val wrapped = largeFont || wrap
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(shape)
                .background(colors.navigation)
                .border(1.dp, colors.divider, shape)
                .padding(4.dp)
                .then(if (fitsEqually || wrapped) Modifier else Modifier.horizontalScroll(scrollState))
                .selectableGroup(),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            if (wrapped) {
                options.chunked(WRAP_COLUMNS).forEachIndexed { row, rowOptions ->
                    Row(
                        modifier = Modifier.height(IntrinsicSize.Min),
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        rowOptions.forEachIndexed { column, label ->
                            val index = row * WRAP_COLUMNS + column
                            Segment(
                                label = label,
                                icon = icons.getOrNull(index),
                                selected = index == selectedIndex,
                                enabled = enabled,
                                wrap = true,
                                modifier = Modifier.weight(1f).fillMaxHeight().optionTag(optionTags, index),
                                onClick = { onSelect(index) },
                            )
                        }
                        // Última linha incompleta: preenche o espaço para manter as colunas iguais.
                        repeat(WRAP_COLUMNS - rowOptions.size) { Box(Modifier.weight(1f)) }
                    }
                }
            } else {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    options.forEachIndexed { index, label ->
                        Segment(
                            label = label,
                            icon = icons.getOrNull(index),
                            selected = index == selectedIndex,
                            enabled = enabled,
                            wrap = false,
                            modifier = (if (fitsEqually) Modifier.weight(1f) else Modifier.widthIn(min = FixedSegment)).optionTag(optionTags, index),
                            onClick = { onSelect(index) },
                        )
                    }
                }
            }
        }
    }
}

private fun Modifier.optionTag(tags: List<String>, index: Int): Modifier = tags.getOrNull(index)?.let { testTag(it) } ?: this

@Composable
private fun Segment(
    label: String,
    icon: Int?,
    selected: Boolean,
    enabled: Boolean,
    wrap: Boolean,
    modifier: Modifier,
    onClick: () -> Unit,
) {
    val colors = LensTheme.colors
    val shape = LensTheme.shapes.control
    val reduceMotion = rememberSystemReduceMotion()
    val colorSpec = remember(reduceMotion) { LensMotion.colorSpec(reduceMotion) }
    val targetTextColor: Color = when {
        !enabled -> colors.control
        selected -> colors.accent
        else -> colors.textSecondary
    }
    val textColor by animateColorAsState(
        targetValue = targetTextColor,
        animationSpec = colorSpec,
        label = "segment_text_color",
    )
    // Selecionado: fundo tangerina translúcido (referência V2), não cinza.
    val bgColor by animateColorAsState(
        targetValue = if (selected) colors.accent.copy(alpha = SELECTED_ALPHA) else Color.Transparent,
        animationSpec = colorSpec,
        label = "segment_bg_color",
    )
    Box(
        modifier = modifier
            // 48 dp é a área de toque mínima e também a altura visível: a pílula ativa fica com 4 dp
            // de folga (padding do contêiner) em cima e embaixo, como na referência 01.
            .heightIn(min = SegmentHeight)
            .clip(shape)
            .background(bgColor)
            .selectable(selected = selected, enabled = enabled, role = Role.RadioButton, onClick = onClick)
            .padding(horizontal = 6.dp, vertical = if (wrap) 6.dp else 0.dp),
        contentAlignment = Alignment.Center,
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            if (icon != null) {
                Icon(
                    painter = painterResource(icon),
                    contentDescription = null,
                    tint = textColor,
                    modifier = Modifier.size(16.dp),
                )
                Box(Modifier.width(6.dp))
            }
            Text(
                text = label,
                fontSize = 14.sp,
                lineHeight = 20.sp,
                fontWeight = if (selected) FontWeight.Bold else FontWeight.SemiBold,
                color = textColor,
                textAlign = TextAlign.Center,
                maxLines = if (wrap) 2 else 1,
                softWrap = wrap,
                overflow = if (wrap) TextOverflow.Ellipsis else TextOverflow.Clip,
            )
        }
    }
}

private const val WRAP_COLUMNS = 2
private val SegmentHeight = 48.dp
private const val SELECTED_ALPHA = 0.16f
private val MinEqualSegment = 76.dp
private val FixedSegment = 84.dp

@LensPreviews
@Composable
private fun LensSegmentedPreview() {
    PromptLensTheme(mode = ThemeMode.System) {
        val options = listOf(
            stringResource(R.string.preview_segment_auto),
            stringResource(R.string.preview_segment_bug_fix),
            stringResource(R.string.preview_segment_spec),
        )
        Box(modifier = Modifier.padding(16.dp)) {
            LensSegmented(options = options, selectedIndex = 0, onSelect = {})
        }
    }
}
