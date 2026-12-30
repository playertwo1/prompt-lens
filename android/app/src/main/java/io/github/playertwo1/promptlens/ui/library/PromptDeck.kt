package io.github.playertwo1.promptlens.ui.library

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.QuickPrompt
import io.github.playertwo1.promptlens.ui.components.LensIconButton
import io.github.playertwo1.promptlens.ui.components.LensMotion
import io.github.playertwo1.promptlens.ui.components.LensPrimaryButton
import io.github.playertwo1.promptlens.ui.components.rememberSystemReduceMotion
import io.github.playertwo1.promptlens.ui.theme.LensBrand
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.launch
import kotlin.math.absoluteValue
import kotlin.math.ceil
import kotlin.math.roundToInt
import kotlin.math.sign

/** Cartas do baralho: atalhos na ordem dos slots e depois os editados por último. */
internal fun deckPrompts(prompts: List<QuickPrompt>): List<QuickPrompt> = prompts
    .sortedWith(compareBy<QuickPrompt> { it.pinSlot ?: Int.MAX_VALUE }.thenByDescending { it.updatedAt })
    .take(DECK_MAX)

private const val DECK_MAX = 8

/**
 * Profundidade da carta [index] com o baralho em [position]: 0 é a da frente, 1 a de trás dela, e um valor
 * entre -1 e 0 é a carta saindo de lado. O baralho dá a volta.
 */
internal fun deckDepth(index: Int, position: Float, count: Int): Float {
    val depth = (index - position).mod(count.toFloat())
    return if (depth > count - 1) depth - count else depth
}

/** Para onde o baralho vai ao soltar: a carta passa com um arrasto claro ou um gesto rápido. */
internal fun deckTarget(start: Int, position: Float, velocity: Float): Int {
    val moved = position - start
    val flung = velocity.absoluteValue > FLING && velocity.sign == moved.sign
    return if (flung || moved.absoluteValue > PASS) start + moved.sign.roundToInt() else start
}

private const val FLING = 1.2f
private const val PASS = 0.3f

/** Baralho de prompts: deslize de lado ou use as setas; o botão põe a carta da frente no rascunho. */
@Composable
internal fun PromptDeck(prompts: List<QuickPrompt>, onUse: (QuickPrompt) -> Unit, onEdit: (QuickPrompt) -> Unit, modifier: Modifier = Modifier) {
    val count = prompts.size
    var target by rememberSaveable { mutableIntStateOf(0) }
    val position = remember { Animatable(target.toFloat()) }
    val spec = LensMotion.tabSpec(rememberSystemReduceMotion())
    val scope = rememberCoroutineScope()
    val front = prompts[target.mod(count)]

    fun goTo(next: Int) {
        target = next
        scope.launch { position.animateTo(next.toFloat(), spec) }
    }

    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            val width = constraints.maxWidth.toFloat()
            val drag = rememberDraggableState { delta -> scope.launch { position.snapTo(position.value - delta / width) } }
            Box(
                Modifier.fillMaxWidth().padding(top = PEEK * PEEKING).draggable(
                    state = drag,
                    orientation = Orientation.Horizontal,
                    enabled = count > 1,
                    onDragStopped = { velocity -> goTo(deckTarget(target, position.value, -velocity / width)) },
                ),
            ) {
                prompts.forEachIndexed { index, prompt ->
                    key(prompt.id) {
                        val isFront = prompt.id == front.id
                        val layer by remember(index, count) { derivedStateOf { -ceil(deckDepth(index, position.value, count)) } }
                        DeckCard(
                            prompt = prompt,
                            isFront = isFront,
                            onEdit = { onEdit(prompt) },
                            place = stringResource(R.string.deck_place, index + 1, count),
                            modifier = Modifier.zIndex(layer).graphicsLayer {
                                val depth = deckDepth(index, position.value, count)
                                if (depth < 0f) {
                                    translationX = depth * size.width * LEAVE
                                    rotationZ = depth * TILT
                                } else {
                                    translationY = -depth * PEEK.toPx()
                                    val scale = 1f - depth * SHRINK
                                    scaleX = scale
                                    scaleY = scale
                                    alpha = (PEEKING + 1 - depth).coerceIn(0f, 1f)
                                }
                            },
                        )
                    }
                }
            }
        }
        val arrow = Modifier.background(LensTheme.colors.surface, CircleShape)
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            if (count > 1) {
                LensIconButton(
                    painter = painterResource(R.drawable.ic_back),
                    contentDescription = stringResource(R.string.deck_previous),
                    onClick = { goTo(target - 1) },
                    modifier = arrow,
                )
            }
            LensPrimaryButton(
                text = stringResource(R.string.deck_use),
                onClick = { onUse(front) },
                modifier = Modifier.weight(1f).testTag("deck_use"),
            )
            if (count > 1) {
                LensIconButton(
                    painter = painterResource(R.drawable.ic_arrow_right),
                    contentDescription = stringResource(R.string.deck_next),
                    onClick = { goTo(target + 1) },
                    modifier = arrow,
                )
            }
        }
    }
}

private val PEEK = 16.dp
private const val PEEKING = 3
private const val SHRINK = 0.05f
private const val LEAVE = 1.15f
private const val TILT = 9f

@Composable
private fun DeckCard(prompt: QuickPrompt, isFront: Boolean, onEdit: () -> Unit, place: String, modifier: Modifier) {
    val colors = LensTheme.colors
    val shape = RoundedCornerShape(30.dp)
    val colorSpec = LensMotion.colorSpec(rememberSystemReduceMotion())
    val ink by animateColorAsState(if (isFront) LensBrand.Ink else colors.text, colorSpec, label = "deck_ink")
    val fill by animateColorAsState(if (isFront) LensBrand.Orange else colors.surface, colorSpec, label = "deck_fill")
    val scale = LocalDensity.current.fontScale.coerceIn(1f, MAX_CARD_SCALE)
    // Só a carta da frente é lida e tocada; as de trás são as mesmas que as setas trazem.
    val access = if (isFront) {
        Modifier
            .clickable(role = Role.Button, onClickLabel = stringResource(R.string.quick_edit_prompt_cd, prompt.title), onClick = onEdit)
            .semantics(mergeDescendants = true) {
                stateDescription = place
                liveRegion = LiveRegionMode.Polite
            }
    } else {
        Modifier.clearAndSetSemantics {}
    }
    Column(
        modifier = modifier
            .testTag(if (isFront) "deck_front" else "deck_card")
            .fillMaxWidth()
            .height(CARD_HEIGHT * scale)
            .clip(shape)
            .background(fill)
            .border(1.dp, if (isFront) fill else colors.divider, shape)
            .then(access)
            .padding(horizontal = 22.dp, vertical = 18.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(
                text = prompt.title,
                style = LensTheme.type.appName,
                color = ink,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            prompt.pinSlot?.let { Text(text = it.toString(), style = LensTheme.type.appName, color = ink) }
        }
        Text(text = prompt.text.trim(), style = LensTheme.type.body, color = ink, overflow = TextOverflow.Ellipsis)
    }
}

private val CARD_HEIGHT = 168.dp
private const val MAX_CARD_SCALE = 1.5f
