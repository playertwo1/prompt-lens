package io.github.playertwo1.promptlens.ui.components

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.ui.theme.LensBrand
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import kotlinx.coroutines.delay

/** Tempo que o dedo precisa ficar no botão. */
internal const val HOLD_MS = 900L
private const val OPEN_HOLE = 0.72f

/**
 * Confirmação por toque longo: a íris se fecha enquanto o dedo segura e abre de novo se ele sair antes.
 * [HOLD_MS] é contado pelo relógio, não pela animação, para valer também com as animações do aparelho
 * desligadas. Leitor de tela e outros serviços de acessibilidade confirmam [action] pelo clique comum;
 * no teclado, vale segurar Enter ou espaço.
 */
@Composable
internal fun LensHoldButton(action: String, text: String, hint: String, onConfirm: () -> Unit, modifier: Modifier = Modifier) {
    var held by remember { mutableStateOf(false) }
    val confirm by rememberUpdatedState(onConfirm)
    val haptics = LocalHapticFeedback.current
    LaunchedEffect(held) {
        if (held) {
            delay(HOLD_MS)
            haptics.performHapticFeedback(HapticFeedbackType.LongPress)
            confirm()
        }
    }
    val reduceMotion = rememberSystemReduceMotion()
    val closing by animateFloatAsState(
        targetValue = if (held) 1f else 0f,
        animationSpec = when {
            reduceMotion -> snap()
            held -> tween(HOLD_MS.toInt(), easing = LinearEasing)
            else -> LensMotion.irisSpec(reduceMotion = false)
        },
        label = "hold_iris",
    )
    val shape = RoundedCornerShape(28.dp)
    val path = remember { Path() }
    Row(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(LensBrand.Orange.copy(alpha = 0.12f))
            .border(1.dp, LensTheme.colors.accent, shape)
            .onKeyEvent { event ->
                val confirms = event.key == Key.Enter || event.key == Key.NumPadEnter || event.key == Key.Spacebar || event.key == Key.DirectionCenter
                if (confirms) held = event.type == KeyEventType.KeyDown
                confirms
            }
            .onFocusChanged { if (!it.isFocused) held = false }
            .focusable()
            .pointerInput(Unit) {
                detectTapGestures(
                    onPress = {
                        held = true
                        try {
                            tryAwaitRelease()
                        } finally {
                            held = false
                        }
                    },
                )
            }
            .semantics(mergeDescendants = true) {
                role = Role.Button
                contentDescription = action
                onClick(label = action) {
                    confirm()
                    true
                }
            }
            .padding(10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Canvas(Modifier.size(56.dp)) {
            val radius = size.minDimension / 2
            drawIris(radius, radius * OPEN_HOLE * (1f - closing).coerceIn(0f, 1f), closing * 90f, path)
        }
        Column(Modifier.weight(1f)) {
            Text(text = text, style = LensTheme.type.action, color = LensTheme.colors.text)
            LensCaption(hint)
        }
    }
}
