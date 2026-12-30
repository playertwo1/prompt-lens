package io.github.playertwo1.promptlens.ui.components

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.theme.LensBrand
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode

/** Quantas lâminas da íris representam a opção: nenhuma, uma, algumas ou todas. */
enum class IrisMark { Closed, One, Some, All }

/** Opção de [LensIrisSelector]. */
class IrisOption(val label: String, val mark: IrisMark, val selected: Boolean, val testTag: String, val onClick: () -> Unit)

internal fun IrisMark.lights(blade: Int): Boolean = when (this) {
    IrisMark.Closed -> false
    IrisMark.One -> blade == 0
    IrisMark.Some -> blade % 2 == 0
    IrisMark.All -> true
}

/** Lâmina [blade] acesa quando a parte que ela representa, entre [parts] partes iguais, está em [done]. */
internal fun bladeIsDone(blade: Int, parts: Int, done: Set<Int>): Boolean = parts > 0 && blade * parts / IRIS_BLADES in done

/** Escolha única em que cada opção é uma pequena íris; as lâminas acesas mostram quanto entra em uso. */
@Composable
fun LensIrisSelector(options: List<IrisOption>, modifier: Modifier = Modifier) {
    val colors = LensTheme.colors
    val shape = LensTheme.shapes.editor
    val columns = if (LocalConfiguration.current.fontScale >= LARGE_FONT_SCALE) 2 else options.size
    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.navigation)
            .border(1.dp, colors.divider, shape)
            .padding(4.dp)
            .selectableGroup(),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        options.chunked(columns.coerceAtLeast(1)).forEach { row ->
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                row.forEach { option -> IrisCell(option, Modifier.weight(1f)) }
            }
        }
    }
}

@Composable
private fun IrisCell(option: IrisOption, modifier: Modifier) {
    val colors = LensTheme.colors
    val colorSpec = LensMotion.colorSpec(rememberSystemReduceMotion())
    val background by animateColorAsState(
        targetValue = if (option.selected) colors.accent.copy(alpha = SELECTED_ALPHA) else Color.Transparent,
        animationSpec = colorSpec,
        label = "iris_cell_background",
    )
    val content by animateColorAsState(
        targetValue = if (option.selected) colors.accent else colors.textSecondary,
        animationSpec = colorSpec,
        label = "iris_cell_content",
    )
    Column(
        modifier = modifier
            .clip(CellShape)
            .background(background)
            .selectable(selected = option.selected, role = Role.RadioButton, onClick = option.onClick)
            .testTag(option.testTag)
            .padding(horizontal = 2.dp, vertical = 10.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        LensMarkIris(
            size = 30.dp,
            hole = if (option.mark == IrisMark.Closed) 0f else MARK_HOLE,
            isLit = option.mark::lights,
            litColors = if (option.selected) LensBrand.Blades else listOf(colors.textSecondary),
        )
        Text(
            text = option.label,
            style = LensTheme.type.caption,
            fontWeight = FontWeight.SemiBold,
            color = content,
            textAlign = TextAlign.Center,
            maxLines = 1,
            // Quatro rótulos lado a lado não cabem inteiros em aparelhos de 360 dp.
            autoSize = TextAutoSize.StepBased(minFontSize = 10.sp, maxFontSize = LensTheme.type.caption.fontSize, stepSize = 0.5.sp),
        )
    }
}

/** Íris pequena com só parte das lâminas acesas. É desenho: quem usa descreve o estado em texto. */
@Composable
internal fun LensMarkIris(
    size: Dp,
    hole: Float,
    isLit: (Int) -> Boolean,
    modifier: Modifier = Modifier,
    litColors: List<Color> = LensBrand.Blades,
) {
    val reduceMotion = rememberSystemReduceMotion()
    val open by animateFloatAsState(hole, LensMotion.irisSpec(reduceMotion), label = "mark_iris_hole")
    val dim = LensTheme.colors.control.copy(alpha = DIM_ALPHA)
    val blades = List(IRIS_BLADES) { index ->
        animateColorAsState(
            targetValue = if (isLit(index)) litColors[index % litColors.size] else dim,
            animationSpec = LensMotion.colorSpec(reduceMotion),
            label = "mark_iris_blade",
        )
    }
    val path = remember { Path() }
    Canvas(modifier.size(size).clearAndSetSemantics {}) {
        val radius = this.size.minDimension / 2
        drawIris(radius, radius * open.coerceIn(0f, 1f), MARK_TURN, path, gap = 1.dp.toPx()) { blades[it].value }
    }
}

/** Título de seção com um atalho à direita. O atalho some quando [onAction] é nulo. */
@Composable
internal fun LensSectionAction(title: String, action: String, onAction: (() -> Unit)?) {
    LensSectionTitle(
        text = title,
        action = onAction?.let {
            {
                Row(
                    modifier = Modifier
                        .defaultMinSize(minHeight = 48.dp)
                        .clip(LensTheme.shapes.control)
                        .clickable(role = Role.Button, onClick = it)
                        .padding(start = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Text(text = action, style = LensTheme.type.caption, fontWeight = FontWeight.SemiBold, color = LensTheme.colors.accent)
                    Icon(
                        painter = painterResource(R.drawable.ic_arrow_right),
                        contentDescription = null,
                        tint = LensTheme.colors.accent,
                        modifier = Modifier.size(16.dp),
                    )
                }
            }
        },
    )
}

private val CellShape = RoundedCornerShape(17.dp)

private const val SELECTED_ALPHA = 0.16f
private const val MARK_HOLE = 0.42f

// A primeira lâmina começa no topo e as outras seguem o sentido do relógio.
private const val MARK_TURN = -90f
private const val DIM_ALPHA = 0.45f

@LensPreviews
@Composable
private fun LensIrisSelectorPreview() {
    PromptLensTheme(mode = ThemeMode.System) {
        LensIrisSelector(
            options = IrisMark.entries.map { mark -> IrisOption(mark.name, mark, mark == IrisMark.All, mark.name) {} },
            modifier = Modifier.padding(16.dp),
        )
    }
}
