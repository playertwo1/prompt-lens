package io.github.playertwo1.promptlens.ui.editor

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitTouchSlopOrCancellation
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.components.LensIconButton
import io.github.playertwo1.promptlens.ui.components.LensMotion
import io.github.playertwo1.promptlens.ui.components.angleDegrees
import io.github.playertwo1.promptlens.ui.components.drawIris
import io.github.playertwo1.promptlens.ui.components.rememberSystemReduceMotion
import io.github.playertwo1.promptlens.ui.theme.LensColors
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/** Posições do anel: cada modo aparece duas vezes, para sempre haver um vizinho à vista. */
private const val STOPS = 8
private const val STOP_DEGREES = 360f / STOPS

/** Medidas do desenho, em unidades do raio do anel (168 no protótipo). */
private const val IRIS_RADIUS = 108f / 168f
private const val LABEL_RADIUS = 140f / 168f
private const val OPEN_HOLE = 62f / 168f
private const val IDLE_HOLE = 54f / 168f
private const val PRESSED_HOLE = 40f / 168f
private const val START_HOLE = 8f / 168f

/** Largura do texto do botão, em fração do anel: cabe no furo da íris com folga. */
private const val LABEL_WIDTH = 96f / 336f
private val MaxDial = 336.dp

/** Posição (sem módulo) que está sob o ponteiro quando o anel girou [angle] graus. */
internal fun dialStop(angle: Float): Int = (-angle / STOP_DEGREES).roundToInt()

internal fun dialIndex(stop: Int, count: Int): Int = stop.mod(count)

/** Ângulo mais próximo de [from] que deixa [index] sob o ponteiro. */
internal fun dialAngle(from: Float, index: Int, count: Int): Float {
    val stop = dialStop(from)
    val forward = (index - stop).mod(count)
    val step = if (forward > count / 2) forward - count else forward
    return -(stop + step) * STOP_DEGREES
}

/** Menor diferença entre dois ângulos, em graus. */
internal fun angleDelta(from: Float, to: Float): Float = (to - from + 180f).mod(360f) - 180f

/**
 * Disco de modos com o obturador no centro. Girar o anel (ou tocar num nome, ou usar as setas) troca o
 * modo; o centro executa [onAction]. No leitor de tela o anel é um controle ajustável.
 */
@Composable
internal fun ModeDial(
    labels: List<String>,
    descriptions: List<String>,
    selectedIndex: Int,
    onSelect: (Int) -> Unit,
    actionLabel: String,
    onAction: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    Column(modifier = modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
        Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            LensIconButton(
                painter = painterResource(R.drawable.ic_back),
                contentDescription = stringResource(R.string.dial_previous_cd),
                onClick = { onSelect(dialIndex(selectedIndex - 1, labels.size)) },
                tint = LensTheme.colors.text,
            )
            Column(modifier = Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(
                    text = labels[selectedIndex],
                    style = LensTheme.type.appName,
                    color = LensTheme.colors.text,
                    textAlign = TextAlign.Center,
                )
                // Todas medidas, só a atual visível: a roda não sobe nem desce ao trocar de modo.
                Box(contentAlignment = Alignment.TopCenter) {
                    descriptions.forEachIndexed { index, description ->
                        Text(
                            text = description,
                            style = LensTheme.type.caption,
                            color = LensTheme.colors.textSecondary,
                            textAlign = TextAlign.Center,
                            modifier = if (index == selectedIndex) Modifier else Modifier.alpha(0f).clearAndSetSemantics {},
                        )
                    }
                }
            }
            LensIconButton(
                painter = painterResource(R.drawable.ic_arrow_right),
                contentDescription = stringResource(R.string.dial_next_cd),
                onClick = { onSelect(dialIndex(selectedIndex + 1, labels.size)) },
                tint = LensTheme.colors.text,
            )
        }
        BoxWithConstraints(modifier = Modifier.fillMaxWidth().padding(top = 8.dp), contentAlignment = Alignment.Center) {
            Dial(
                size = min(maxWidth, MaxDial),
                labels = labels,
                selectedIndex = selectedIndex,
                onSelect = onSelect,
                actionLabel = actionLabel,
                onAction = onAction,
                enabled = enabled,
            )
        }
    }
}

@Composable
private fun Dial(
    size: Dp,
    labels: List<String>,
    selectedIndex: Int,
    onSelect: (Int) -> Unit,
    actionLabel: String,
    onAction: () -> Unit,
    enabled: Boolean,
) {
    val count = labels.size
    val colors = LensTheme.colors
    val reduceMotion = rememberSystemReduceMotion()
    val spring = remember(reduceMotion) { LensMotion.dialSpec(reduceMotion) }
    val angle = remember { Animatable(dialAngle(0f, selectedIndex, count)) }
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    val select by rememberUpdatedState(onSelect)
    LaunchedEffect(selectedIndex, count) {
        if (dialIndex(dialStop(angle.targetValue), count) != selectedIndex) {
            angle.animateTo(dialAngle(angle.value, selectedIndex, count), spring)
        }
    }
    val settle: (Int) -> Unit = { stop ->
        scope.launch { angle.animateTo(-stop * STOP_DEGREES, spring) }
        select(dialIndex(stop, count))
    }

    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    var entered by remember { mutableStateOf(reduceMotion) }
    LaunchedEffect(Unit) { entered = true }
    val hole by animateFloatAsState(
        targetValue = when {
            !entered -> START_HOLE
            pressed && enabled -> PRESSED_HOLE
            enabled -> OPEN_HOLE
            else -> IDLE_HOLE
        },
        animationSpec = LensMotion.irisSpec(reduceMotion),
        label = "dial_hole",
    )

    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current
    // O nome do modo também aparece acima, no tamanho do sistema; no anel ele tem um teto para caber no arco.
    val labelStyle = LensTheme.type.caption.copy(
        fontWeight = LensTheme.type.action.fontWeight,
        fontSize = with(density) { minOf(13.sp.toPx(), 17.dp.toPx()).toSp() },
    )
    val names = remember(labels, labelStyle, measurer, density) { labels.map { measurer.measure(it, labelStyle, softWrap = false, maxLines = 1) } }
    val path = remember { Path() }
    val ringDescription = stringResource(R.string.dial_mode_cd)

    Box(modifier = Modifier.size(size), contentAlignment = Alignment.Center) {
        Canvas(
            modifier = Modifier
                .fillMaxSize()
                .testTag("mode_dial")
                .semantics {
                    contentDescription = ringDescription
                    stateDescription = labels[selectedIndex]
                    progressBarRangeInfo = ProgressBarRangeInfo(
                        current = selectedIndex.toFloat(),
                        range = 0f..(count - 1).toFloat(),
                        steps = (count - 2).coerceAtLeast(0),
                    )
                    setProgress { value ->
                        val index = value.roundToInt().coerceIn(0, count - 1)
                        if (index == selectedIndex) {
                            false
                        } else {
                            onSelect(index)
                            true
                        }
                    }
                }
                .pointerInput(count, spring) {
                    awaitEachGesture {
                        val down = awaitFirstDown()
                        val middle = Offset(this.size.width / 2f, this.size.height / 2f)
                        val from = down.position - middle
                        if (from.getDistance() > this.size.width / 2f) return@awaitEachGesture
                        // Dentro do anel o arrasto é da roda em qualquer direção; a tela rola fora dele.
                        val turning = awaitTouchSlopOrCancellation(down.id) { change, _ -> change.consume() }
                        if (turning == null) {
                            val up = currentEvent.changes.firstOrNull { it.id == down.id }
                            val tapped = up != null &&
                                !up.pressed &&
                                !up.isConsumed &&
                                (up.position - down.position).getDistance() < viewConfiguration.touchSlop
                            if (tapped) {
                                // Topo = -90 graus na tela; o nome tocado vem para baixo do ponteiro.
                                val offset = angleDelta(-90f, from.angleDegrees())
                                settle(dialStop(angle.targetValue - offset))
                            }
                            return@awaitEachGesture
                        }
                        var last = (turning.position - middle).angleDegrees()
                        var current = angle.value
                        var stop = dialStop(current)
                        drag(turning.id) { change ->
                            val now = (change.position - middle).angleDegrees()
                            current += angleDelta(last, now)
                            last = now
                            val target = current
                            scope.launch { angle.snapTo(target) }
                            if (dialStop(current) != stop) {
                                stop = dialStop(current)
                                haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                            }
                            change.consume()
                        }
                        settle(stop)
                    }
                },
        ) {
            val radius = this.size.minDimension / 2
            drawRing(radius, angle.value, names, colors)
            drawIris(radius * IRIS_RADIUS, radius * hole, 20f + angle.value / 2, path)
            drawPointer(radius, colors, path)
        }
        Box(
            modifier = Modifier
                .size(size * (OPEN_HOLE * 1.1f))
                .clip(CircleShape)
                .clickable(
                    interactionSource = interaction,
                    indication = null,
                    enabled = enabled,
                    role = Role.Button,
                    onClick = {
                        haptics.performHapticFeedback(HapticFeedbackType.Confirm)
                        onAction()
                    },
                ),
            contentAlignment = Alignment.Center,
        ) {
            BasicText(
                // Uma palavra por linha: com fonte ampliada o texto encolhe em vez de quebrar no meio.
                text = actionLabel.replaceFirst(' ', '\n'),
                style = LensTheme.type.appName.copy(
                    color = if (enabled) colors.text else colors.textSecondary,
                    textAlign = TextAlign.Center,
                    lineHeight = 1.15f.em,
                ),
                softWrap = false,
                autoSize = TextAutoSize.StepBased(minFontSize = 8.sp, maxFontSize = 18.sp),
                modifier = Modifier.widthIn(max = size * LABEL_WIDTH).clearAndSetSemantics { text = AnnotatedString(actionLabel) },
            )
        }
    }
}

private fun DrawScope.drawRing(radius: Float, angle: Float, names: List<TextLayoutResult>, colors: LensColors) {
    drawCircle(color = colors.surface, radius = radius)
    val teeth = 96
    val current = dialStop(angle)
    rotate(angle) {
        repeat(teeth) { index ->
            rotate(index * 360f / teeth) { drawTick(radius, 1f, 0.955f, colors.divider, radius * 0.02f) }
        }
        repeat(STOPS * 8) { index ->
            val major = index % 8 == 0
            val end = if (major) 0.68f else 0.665f
            rotate(index * STOP_DEGREES / 8) {
                drawTick(radius, end + if (major) 0.045f else 0.025f, end, if (major) colors.text else colors.control, radius * 0.007f)
            }
        }
        repeat(STOPS) { stop ->
            val name = names[dialIndex(stop, names.size)]
            val color = if (stop == current.mod(STOPS)) colors.accent else colors.text
            rotate(stop * STOP_DEGREES) {
                drawText(
                    textLayoutResult = name,
                    color = color,
                    topLeft = Offset(center.x - name.size.width / 2f, center.y - radius * LABEL_RADIUS - name.size.height / 2f),
                )
            }
        }
    }
}

private fun DrawScope.drawTick(radius: Float, from: Float, to: Float, color: Color, width: Float) {
    drawLine(color, Offset(center.x, center.y - radius * from), Offset(center.x, center.y - radius * to), strokeWidth = width)
}

private fun DrawScope.drawPointer(radius: Float, colors: LensColors, path: Path) {
    val half = radius * 0.05f
    val top = center.y - radius * 1.03f
    path.rewind()
    path.moveTo(center.x - half, top)
    path.lineTo(center.x + half, top)
    path.lineTo(center.x, top + half * 1.7f)
    path.close()
    drawPath(path, colors.accent)
}
