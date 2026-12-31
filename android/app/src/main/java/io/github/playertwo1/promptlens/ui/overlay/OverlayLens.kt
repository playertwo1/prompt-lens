package io.github.playertwo1.promptlens.ui.overlay

import android.view.MotionEvent
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.pointerInteropFilter
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.overlay.LensSide
import io.github.playertwo1.promptlens.overlay.MoveDirection
import io.github.playertwo1.promptlens.overlay.OverlayActions
import io.github.playertwo1.promptlens.overlay.OverlayActivity
import io.github.playertwo1.promptlens.overlay.OverlayGeometry
import io.github.playertwo1.promptlens.overlay.OverlayPetal
import io.github.playertwo1.promptlens.overlay.PetalGeometry
import io.github.playertwo1.promptlens.overlay.PetalWindow
import io.github.playertwo1.promptlens.ui.components.LensMotion
import io.github.playertwo1.promptlens.ui.components.drawIris
import io.github.playertwo1.promptlens.ui.components.rememberSystemReduceMotion
import io.github.playertwo1.promptlens.ui.swarm.rememberLoop
import io.github.playertwo1.promptlens.ui.theme.LensBrand
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Lente recolhida: 56 dp, alvo tocável inteiro. Toque simples expande; segurar abre as pétalas; arrasto
 * acima do touchSlop move a lente, que rola com o dedo e encaixa na borda mais próxima ao soltar.
 */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun OverlayLens(
    activity: OverlayActivity,
    actions: OverlayActions,
    moveLabels: List<Pair<String, MoveDirection>>,
    modifier: Modifier = Modifier,
    petalsOpen: Boolean = false,
) {
    val view = LocalViewConfiguration.current
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current.density
    val touch = remember(scope) { LensTouchState(scope) }
    val stateLabel = stateLabel(activity)
    val lensDescription = stringResource(R.string.overlay_lens_cd)
    val expandLabel = stringResource(R.string.overlay_expand_cd)
    val closeLabel = stringResource(R.string.overlay_petals_close)
    val agentLabel = stringResource(R.string.overlay_open_agent)
    val moveActions = moveLabels.map { (label, direction) ->
        CustomAccessibilityAction(label) {
            actions.onMove(direction)
            true
        }
    }
    // Com leitor de tela, o atalho do agente não depende de segurar a lente.
    val agentAction = CustomAccessibilityAction(agentLabel) {
        actions.onPetal(OverlayPetal.Agent)
        true
    }
    Box(
        modifier = modifier
            .size(OverlayGeometry.LENS_DP.dp)
            .clip(CircleShape)
            .background(LensBrand.Ink)
            .border(2.dp, LensBrand.Orange, CircleShape)
            .pointerInteropFilter { event ->
                touch.handle(event, view.touchSlop, view.longPressTimeoutMillis, actions) {
                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                }
            }
            .semantics(mergeDescendants = true) {
                contentDescription = lensDescription
                role = Role.Button
                stateDescription = stateLabel ?: expandLabel
                customActions = moveActions + agentAction
                onClick(label = if (petalsOpen) closeLabel else expandLabel) {
                    actions.onLensTap()
                    true
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        LensBlades(running = activity == OverlayActivity.Running, open = petalsOpen, roll = { touch.roll.floatValue / density * ROLL })
        if (activity != OverlayActivity.Idle) {
            ActivityBadge(activity = activity, modifier = Modifier.align(Alignment.BottomEnd))
        }
    }
}

/** Íris da lente: gira enquanto há trabalho em andamento e abre com as pétalas. */
@Composable
private fun LensBlades(running: Boolean, open: Boolean, roll: () -> Float) {
    val reduceMotion = rememberSystemReduceMotion()
    val hole by animateFloatAsState(if (open) OPEN_HOLE else IDLE_HOLE, LensMotion.irisSpec(reduceMotion), label = "lens_hole")
    val turn = rememberLoop(moving = running && !reduceMotion, durationMillis = TURN_MS)
    val path = remember { Path() }
    Canvas(Modifier.size(44.dp)) {
        val radius = size.minDimension / 2
        drawIris(radius, radius * hole.coerceIn(0f, 1f), turn.value * FULL_TURN + roll() + hole * OPEN_TURN, path)
    }
}

private const val IDLE_HOLE = 0.42f
private const val OPEN_HOLE = 0.72f
private const val OPEN_TURN = 180f
private const val FULL_TURN = 360f
private const val TURN_MS = 5_000

/** Graus que a íris rola por dp arrastado. */
private const val ROLL = 1.6f

/**
 * Pétalas: atalhos que saem da lente segurada. [window] diz onde a lente ficou dentro da janela maior.
 * Tocar fora delas fecha; com movimento reduzido elas já aparecem no lugar.
 */
@Composable
internal fun OverlayPetals(
    window: PetalWindow,
    side: LensSide,
    actions: OverlayActions,
    lens: @Composable (Modifier) -> Unit,
) {
    val reduceMotion = rememberSystemReduceMotion()
    val open = remember { Animatable(0f) }
    LaunchedEffect(reduceMotion) { open.animateTo(1f, LensMotion.irisSpec(reduceMotion)) }
    val close by rememberUpdatedState(actions::onClosePetals)
    val px = LocalDensity.current.density
    Box(Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { close() } }) {
        OverlayPetal.entries.forEach { petal ->
            val centerX = window.lensX + OverlayGeometry.LENS_DP * px / 2
            val centerY = window.lensY + OverlayGeometry.LENS_DP * px / 2
            val half = PetalGeometry.PETAL_DP * px / 2
            Petal(
                petal = petal,
                onClick = { actions.onPetal(petal) },
                modifier = Modifier
                    .absoluteOffset {
                        // O alvo de toque já nasce no lugar final; só o desenho sai da lente.
                        val (x, y) = PetalGeometry.offset(petal.ordinal, side, PetalGeometry.REACH_DP * px, 1f)
                        IntOffset((centerX + x - half).toInt(), (centerY + y - half).toInt())
                    }
                    .graphicsLayer {
                        val reach = PetalGeometry.REACH_DP * px
                        val (x, y) = PetalGeometry.offset(petal.ordinal, side, reach, open.value)
                        val (finalX, finalY) = PetalGeometry.offset(petal.ordinal, side, reach, 1f)
                        translationX = x - finalX
                        translationY = y - finalY
                        val scale = SEED + (1f - SEED) * open.value
                        scaleX = scale
                        scaleY = scale
                        alpha = (open.value * 2f).coerceIn(0f, 1f)
                    },
            )
        }
        lens(Modifier.absoluteOffset { IntOffset(window.lensX, window.lensY) })
    }
}

private const val SEED = 0.3f

@Composable
private fun Petal(petal: OverlayPetal, onClick: () -> Unit, modifier: Modifier) {
    val colors = LensTheme.colors
    val main = petal == OverlayPetal.Improve
    val density = LocalDensity.current
    Box(
        modifier = modifier
            .testTag("petal_${petal.name}")
            .size(PetalGeometry.PETAL_DP.dp)
            .clip(CircleShape)
            .background(if (main) LensBrand.Orange else colors.surface)
            .border(1.dp, if (main) LensBrand.Orange else colors.divider, CircleShape)
            .clickable(role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        // O círculo tem tamanho fixo: a fonte cresce só até onde a palavra ainda cabe inteira.
        CompositionLocalProvider(
            LocalDensity provides Density(density.density, density.fontScale.coerceAtMost(MAX_PETAL_FONT)),
        ) {
            Text(
                text = stringResource(
                    when (petal) {
                        OverlayPetal.Improve -> R.string.overlay_tab_improve
                        OverlayPetal.Agent -> R.string.overlay_tab_agent
                        OverlayPetal.OpenApp -> R.string.overlay_petal_app
                    },
                ),
                style = LensTheme.type.caption,
                color = if (main) LensBrand.Ink else colors.text,
                textAlign = TextAlign.Center,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(horizontal = 4.dp),
            )
        }
    }
}

private const val MAX_PETAL_FONT = 1.15f

/**
 * Ponto de estado: forma e cor diferentes, sem conteúdo do rascunho. Descrição por semantics.
 * Em andamento usa traço interrompido, que se distingue mesmo com o movimento reduzido.
 */
@Composable
private fun ActivityBadge(activity: OverlayActivity, modifier: Modifier = Modifier) {
    val colors = LensTheme.colors
    val (background, glyph) = when (activity) {
        OverlayActivity.Running -> colors.activity to R.drawable.ic_overlay_badge_running
        OverlayActivity.Done -> colors.success to R.drawable.ic_check
        OverlayActivity.Failed -> colors.error to R.drawable.ic_close
        OverlayActivity.Idle -> return
    }
    Box(
        modifier = modifier
            .size(18.dp)
            .clip(CircleShape)
            .background(background),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            painter = painterResource(glyph),
            contentDescription = null,
            tint = colors.background,
            modifier = Modifier.size(12.dp),
        )
    }
}

@Composable
private fun stateLabel(activity: OverlayActivity): String? = when (activity) {
    OverlayActivity.Idle -> null
    OverlayActivity.Running -> stringResource(R.string.overlay_state_running)
    OverlayActivity.Done -> stringResource(R.string.overlay_state_done)
    OverlayActivity.Failed -> stringResource(R.string.overlay_state_failed)
}

/**
 * Toques da lente. Usa coordenadas brutas da tela: a própria janela se move durante o arrasto, então
 * coordenadas locais oscilariam. Só o primeiro gesto reconhecido vale: toque, segurar ou arrasto.
 */
private class LensTouchState(private val scope: CoroutineScope) {
    private var downRawX = 0f
    private var downRawY = 0f
    private var dragging = false
    private var held = false
    private var hold: Job? = null

    /** Distância horizontal arrastada, em pixels. A íris rola com ela e fica onde parou. */
    val roll = mutableFloatStateOf(0f)
    private var rollStart = 0f

    fun handle(event: MotionEvent, slop: Float, holdMs: Long, actions: OverlayActions, onHeld: () -> Unit): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downRawX = event.rawX
                downRawY = event.rawY
                dragging = false
                held = false
                rollStart = roll.floatValue
                hold?.cancel()
                hold = scope.launch {
                    delay(holdMs)
                    held = true
                    onHeld()
                    actions.onLensHold()
                }
            }
            MotionEvent.ACTION_MOVE -> move(event.rawX - downRawX, event.rawY - downRawY, slop, actions)
            MotionEvent.ACTION_UP -> release(tapped = true, actions)
            MotionEvent.ACTION_CANCEL -> release(tapped = false, actions)
        }
        return true
    }

    private fun move(dx: Float, dy: Float, slop: Float, actions: OverlayActions) {
        if (held) return
        if (!dragging && OverlayGeometry.isDrag(dx, dy, slop)) {
            dragging = true
            hold?.cancel()
            actions.onLensDragStart()
        }
        if (dragging) {
            roll.floatValue = rollStart + dx
            actions.onLensDrag(dx, dy)
        }
    }

    private fun release(tapped: Boolean, actions: OverlayActions) {
        hold?.cancel()
        when {
            dragging -> actions.onLensDragEnd()
            tapped && !held -> actions.onLensTap()
        }
        dragging = false
        held = false
    }
}
