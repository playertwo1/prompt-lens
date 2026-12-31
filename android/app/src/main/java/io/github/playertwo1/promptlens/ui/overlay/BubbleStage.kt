package io.github.playertwo1.promptlens.ui.overlay

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.ui.components.LensMotion
import io.github.playertwo1.promptlens.ui.components.drawIris
import io.github.playertwo1.promptlens.ui.components.rememberSystemReduceMotion
import io.github.playertwo1.promptlens.ui.theme.LensBrand
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/** Larguras das linhas de texto do app de mentira atrás do balão. */
private val LINES = listOf(0.7f, 1f, 0.92f, 0.4f, 1f, 0.84f)

/**
 * Demonstração do balão sobre outro app: ligado, ele rola até a borda e abre; desligado, espera fechado no
 * meio. É só desenho; o estado está no título logo abaixo.
 */
@Composable
internal fun BubbleStage(active: Boolean, modifier: Modifier = Modifier) {
    val colors = LensTheme.colors
    val place by animateFloatAsState(
        if (active) 1f else 0f,
        LensMotion.dialSpec(rememberSystemReduceMotion()),
        label = "bubble_place",
    )
    val path = remember { Path() }
    Canvas(modifier.fillMaxWidth().height(210.dp).clip(LensTheme.shapes.panel).clearAndSetSemantics {}) {
        drawRect(colors.surface)
        val margin = 24.dp.toPx()
        val line = 12.dp.toPx()
        LINES.forEachIndexed { index, part ->
            drawRoundRect(
                color = colors.divider,
                topLeft = Offset(margin, margin + index * line * 2.4f),
                size = Size((size.width - margin * 3.5f) * part, line),
                cornerRadius = CornerRadius(line / 2),
            )
        }
        val radius = 42.dp.toPx()
        val start = Offset(size.width * 0.5f, size.height * 0.62f)
        val end = Offset(size.width - radius - 10.dp.toPx(), size.height * 0.5f)
        val spot = start + (end - start) * place
        translate(spot.x - center.x, spot.y - center.y) {
            drawCircle(LensBrand.Ink, radius)
            val iris = radius * 0.86f
            drawIris(iris, iris * (0.08f + 0.44f * place).coerceIn(0f, 1f), (spot.x - start.x) / size.width * ROLL, path)
        }
    }
}

private const val ROLL = 400f
