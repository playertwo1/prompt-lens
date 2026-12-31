package io.github.playertwo1.promptlens.ui.editor

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitTouchSlopOrCancellation
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathOperation
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.components.InlineMarks
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.components.LensMotion
import io.github.playertwo1.promptlens.ui.components.LocalInlineMarks
import io.github.playertwo1.promptlens.ui.components.rememberSystemReduceMotion
import io.github.playertwo1.promptlens.ui.theme.LensBrand
import io.github.playertwo1.promptlens.ui.theme.LensColorsOverride
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlin.math.hypot

private val WORD = Regex("[\\p{L}\\p{N}_]+")

/** Palavras curtas ("de", "o") só contam como do rascunho ao lado de uma palavra maior que também veio dele. */
private const val MIN_WORD = 4

internal fun draftWords(draft: String): Set<String> = WORD.findAll(draft).map { it.value.lowercase() }.toSet()

/** Trechos de [text] feitos só de palavras que já estavam no rascunho. */
internal fun keptRanges(text: String, words: Set<String>): List<IntRange> = wordRuns(text) { it in words }

/** Trechos de [text] feitos só de palavras que não estavam em [words]. */
internal fun newRanges(text: String, words: Set<String>): List<IntRange> = wordRuns(text) { it !in words }

/** Sequências de palavras aceitas por [matches]; as que só têm palavras curtas ficam de fora. */
private fun wordRuns(text: String, matches: (String) -> Boolean): List<IntRange> {
    val ranges = mutableListOf<IntRange>()
    var run: IntRange? = null
    var strong = false
    fun close() {
        run?.takeIf { strong }?.let { ranges += it }
        run = null
        strong = false
    }
    WORD.findAll(text).forEach { match ->
        val word = match.value.lowercase()
        if (matches(word)) {
            run = (run?.first ?: match.range.first)..match.range.last
            strong = strong || word.length >= MIN_WORD
        } else {
            close()
        }
    }
    close()
    return ranges
}

/**
 * Resultado com uma lente por cima: dentro dela, em preto, o que já estava no rascunho. A lente segue o
 * dedo, vai até onde a pessoa toca e pode abrir sobre o texto inteiro. É só visual: o leitor de tela lê
 * o resultado uma vez, e o rascunho completo continua na aba Original.
 */
@Composable
internal fun DraftLens(draft: String, result: String) {
    val reduceMotion = rememberSystemReduceMotion()
    val density = LocalDensity.current
    var whole by rememberSaveable { mutableStateOf(false) }
    var bounds by remember { mutableStateOf(IntSize.Zero) }
    val widest = with(density) { 80.dp.toPx() }
    // Resultado curto: a lente encolhe para não cobrir o que está em volta do texto.
    val lens = if (bounds.height == 0) widest else minOf(widest, bounds.height / 2f)
    var position by remember(result) { mutableStateOf(with(density) { Offset(150.dp.toPx(), 150.dp.toPx()) }) }
    var entered by remember { mutableStateOf(reduceMotion) }
    LaunchedEffect(Unit) { entered = true }
    val radius by animateFloatAsState(
        targetValue = when {
            !entered -> 0f
            whole -> hypot(bounds.width.toFloat(), bounds.height.toFloat())
            else -> lens
        },
        animationSpec = LensMotion.irisSpec(reduceMotion),
        label = "draft_lens_radius",
    )
    val marks = remember(draft) {
        val words = draftWords(draft)
        InlineMarks(SpanStyle(color = LensBrand.Glow, background = LensBrand.Ink)) { keptRanges(it, words) }
    }

    Column {
        Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            LensCaption(
                stringResource(if (whole) R.string.draft_lens_whole_hint else R.string.draft_lens_hint),
                modifier = Modifier.weight(1f),
            )
            TextButton(onClick = { whole = !whole }, modifier = Modifier.testTag("draft_lens_toggle")) {
                Text(
                    text = stringResource(if (whole) R.string.draft_lens_close else R.string.draft_lens_show_all),
                    style = LensTheme.type.action,
                    color = LensTheme.colors.accent,
                )
            }
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .onSizeChanged { bounds = it }
                .pointerInput(whole, lens) {
                    // Aberta sobre tudo, a lente não captura gestos: a tela continua rolando.
                    if (whole) return@pointerInput
                    awaitEachGesture {
                        val down = awaitFirstDown()
                        val held = (down.position - lensCenter(position, size, lens)).getDistance() <= lens
                        val moving = awaitTouchSlopOrCancellation(down.id) { change, _ -> if (held) change.consume() }
                        if (moving != null) {
                            position = lensCenter(position, size, lens)
                            var last = moving.position
                            drag(moving.id) { change ->
                                position = lensCenter(position + change.position - last, size, lens)
                                last = change.position
                                change.consume()
                            }
                        } else {
                            val up = currentEvent.changes.firstOrNull { it.id == down.id }
                            if (up != null && !up.pressed && !up.isConsumed) position = lensCenter(up.position, size, lens)
                        }
                    }
                },
        ) {
            ResultSections(text = result)
            LensColorsOverride(lensInk()) {
                CompositionLocalProvider(LocalInlineMarks provides marks) {
                    val circle = remember { Path() }
                    val page = remember { Path() }
                    Box(
                        modifier = Modifier
                            .matchParentSize()
                            .clearAndSetSemantics {}
                            .drawWithContent {
                                val middle = lensCenter(position, bounds, lens)
                                circle.rewind()
                                circle.addOval(Rect(middle, radius.coerceAtLeast(0f)))
                                if (whole) {
                                    // Aberta, a lente fica na área do texto e não cobre os controles em volta.
                                    val side = 12.dp.toPx()
                                    page.rewind()
                                    page.addRoundRect(
                                        RoundRect(Rect(-side, 0f, size.width + side, size.height), CornerRadius(20.dp.toPx())),
                                    )
                                    circle.op(circle, page, PathOperation.Intersect)
                                }
                                clipPath(circle) {
                                    drawRect(LensBrand.Orange, topLeft = Offset(-size.width, -size.height), size = size * 3f)
                                    this@drawWithContent.drawContent()
                                }
                                if (!whole) drawCircle(LensBrand.Glow, radius.coerceAtLeast(0f), middle, style = Stroke(4.dp.toPx()))
                            },
                    ) {
                        ResultSections(text = result)
                    }
                }
            }
        }
    }
}

/** Mantém a lente inteira sobre o texto na vertical e com pelo menos metade dela na horizontal. */
internal fun lensCenter(wanted: Offset, bounds: IntSize, radius: Float): Offset = Offset(
    x = clampOrMiddle(wanted.x, radius / 2, bounds.width.toFloat()),
    y = clampOrMiddle(wanted.y, radius, bounds.height.toFloat()),
)

private fun clampOrMiddle(value: Float, margin: Float, length: Float): Float = if (length <= margin * 2) length / 2 else value.coerceIn(margin, length - margin)

@Composable
private fun lensInk() = LensTheme.colors.copy(
    navigation = LensBrand.Blades.last(),
    divider = LensBrand.Ink.copy(alpha = 0.25f),
    text = LensBrand.Ink,
    textSecondary = LensBrand.Ink,
    accent = LensBrand.Ink,
)
