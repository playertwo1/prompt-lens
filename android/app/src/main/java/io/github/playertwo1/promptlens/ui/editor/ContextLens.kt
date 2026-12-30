package io.github.playertwo1.promptlens.ui.editor

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.ContextLevel
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.MAX_CONTEXT_LEVEL
import io.github.playertwo1.promptlens.editor.MIN_CONTEXT_LEVEL
import io.github.playertwo1.promptlens.editor.PayloadResult
import io.github.playertwo1.promptlens.editor.contextLevelOf
import io.github.playertwo1.promptlens.ui.components.LensMotion
import io.github.playertwo1.promptlens.ui.components.drawIris
import io.github.playertwo1.promptlens.ui.components.rememberSystemReduceMotion
import io.github.playertwo1.promptlens.ui.theme.LensBrand
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

/** Prévia do envio do rascunho atual, refeita quando o texto, os anexos, o nível ou o orçamento mudam. */
@Composable
internal fun rememberPayloadPreview(session: EditorSession): PayloadResult? {
    val state by session.state.collectAsStateWithLifecycle()
    val encoding by session.tokenEncoding.collectAsStateWithLifecycle()
    val budget by session.customTokenBudget.collectAsStateWithLifecycle()
    val draft = state.draft
    val result by produceState<PayloadResult?>(initialValue = null, draft, encoding, budget) {
        value = withContext(Dispatchers.Default) { session.buildPreview(draft) }
    }
    return result
}

/** Abertura da íris em cada nível, como parte do raio. Desligado fecha; Máximo quase some com as lâminas. */
internal fun levelHole(level: Int): Float = HOLES[level.coerceIn(MIN_CONTEXT_LEVEL, MAX_CONTEXT_LEVEL) - MIN_CONTEXT_LEVEL]

private val HOLES = listOf(0f, 0.36f, 0.58f, 0.8f, 0.95f)

/** Nomes que cabem atrás da íris, do centro para fora: abrir a lente revela mais. */
internal fun lensNames(names: List<String>): List<String> = names.take(LINES.size).map { if (it.length > NAME_CHARS) it.take(NAME_CHARS - 1) + "…" else it }

/** Altura de cada nome, em partes do raio. */
private val LINES = listOf(0f, -0.2f, 0.2f, -0.4f, 0.4f, -0.6f, 0.6f)
private const val NAME_CHARS = 18
private const val MAX_NAME_WIDTH = 1.3f

/**
 * Nível de contexto como abertura de lente: por trás das lâminas ficam as fontes que acompanham o pedido.
 * Quem ajusta é o controle deslizante; a íris só acompanha, e as fontes também aparecem em texto na tela
 * Contexto, então o desenho não é lido.
 */
@Composable
internal fun ContextLens(session: EditorSession, result: PayloadResult?, modifier: Modifier = Modifier) {
    val state by session.state.collectAsStateWithLifecycle()
    val number = state.draft.level
    val level = contextLevelOf(number)
    val colors = LensTheme.colors
    val payload = (result as? PayloadResult.Ready)?.payload
    val draftName = stringResource(R.string.context_source_draft)
    val names = lensNames(payload?.sources.orEmpty().map { if (it.attachmentId == null) draftName else it.name })
    val hole by animateFloatAsState(levelHole(number), LensMotion.irisSpec(rememberSystemReduceMotion()), label = "context_hole")
    val measurer = rememberTextMeasurer()
    val style = LensTheme.type.code
    val path = remember { Path() }
    Column(modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
        Canvas(Modifier.size(LensDiameter).clearAndSetSemantics {}) {
            val radius = size.minDimension / 2
            drawCircle(colors.surface, radius - 1f)
            names.forEachIndexed { index, name ->
                val layout = measurer.measure(name, style, maxLines = 1)
                // Fonte grande não pode passar da lente.
                val room = radius * MAX_NAME_WIDTH
                if (layout.size.width <= room) {
                    drawText(layout, colors.text, center + Offset(-layout.size.width / 2f, radius * LINES[index] - layout.size.height / 2f))
                }
            }
            drawIris(radius, radius * hole.coerceIn(0f, 1f), HOLE_TURN * (1f - hole), path)
        }
        Text(
            text = levelName(level),
            style = LensTheme.type.title,
            color = colors.text,
            modifier = Modifier.padding(top = 14.dp).clearAndSetSemantics {},
        )
        // Duas linhas reservadas: o controle não pode fugir do dedo quando a descrição muda de tamanho.
        Text(
            text = levelDescription(level),
            style = LensTheme.type.caption,
            color = colors.textSecondary,
            textAlign = TextAlign.Center,
            minLines = 2,
        )
        val label = stringResource(R.string.context_depth)
        val value = stringResource(R.string.context_depth_value, levelName(level), number, MAX_CONTEXT_LEVEL)
        Slider(
            value = number.toFloat(),
            onValueChange = { next -> next.roundToInt().let { if (it != number) session.setLevel(it) } },
            valueRange = MIN_CONTEXT_LEVEL.toFloat()..MAX_CONTEXT_LEVEL.toFloat(),
            steps = MAX_CONTEXT_LEVEL - MIN_CONTEXT_LEVEL - 1,
            colors = SliderDefaults.colors(
                thumbColor = LensBrand.Orange,
                activeTrackColor = LensBrand.Orange,
                activeTickColor = LensBrand.Ink,
                inactiveTrackColor = colors.divider,
                inactiveTickColor = colors.control,
            ),
            modifier = Modifier.testTag("context_level").semantics {
                contentDescription = label
                stateDescription = value
            },
        )
    }
}

private val LensDiameter = 236.dp
private const val HOLE_TURN = 60f

@Composable
internal fun levelName(level: ContextLevel): String = stringResource(
    when (level) {
        ContextLevel.Off -> R.string.context_level_off
        ContextLevel.Basic -> R.string.context_level_basic
        ContextLevel.Standard -> R.string.context_level_standard
        ContextLevel.Deep -> R.string.context_level_deep
        ContextLevel.Max -> R.string.context_level_max
    },
)

@Composable
private fun levelDescription(level: ContextLevel): String = when (level) {
    ContextLevel.Off -> stringResource(R.string.context_off_note)
    else -> stringResource(R.string.context_level_budget, level.budget)
}
