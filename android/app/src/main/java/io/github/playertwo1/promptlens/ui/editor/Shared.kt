package io.github.playertwo1.promptlens.ui.editor

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.editor.ResultSource
import io.github.playertwo1.promptlens.ui.components.LensCaption
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/** Título grande de tela (28 sp). */
@Composable
fun LensScreenTitle(text: String, modifier: Modifier = Modifier) {
    Text(
        text = text,
        style = LensTheme.type.title,
        color = LensTheme.colors.text,
        modifier = modifier.fillMaxWidth().padding(top = 10.dp, bottom = 18.dp),
    )
}

/** Linha de contexto: pasta/projeto à esquerda e nível de contexto (com as barras) à direita. */
@Composable
fun LensContextStrip(
    level: Int,
    onOpenContext: () -> Unit,
    modifier: Modifier = Modifier,
    projectName: String? = null,
) {
    val colors = LensTheme.colors
    Row(
        modifier = modifier.fillMaxWidth().defaultMinSize(minHeight = 48.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            painter = painterResource(R.drawable.ic_nav_folder),
            contentDescription = null,
            tint = colors.textSecondary,
            modifier = Modifier.size(17.dp),
        )
        Spacer(Modifier.width(7.dp))
        Text(
            text = projectName ?: stringResource(R.string.context_no_project),
            style = LensTheme.type.caption,
            color = colors.textSecondary,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        Row(
            modifier = Modifier
                .clip(RoundedCornerShape(12.dp))
                .clickable(role = Role.Button, onClick = onOpenContext)
                .defaultMinSize(minHeight = 48.dp)
                .padding(horizontal = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            SignalBars(level = level)
            Spacer(Modifier.width(7.dp))
            Text(
                text = stringResource(R.string.context_level_summary, level),
                style = LensTheme.type.caption,
                color = colors.textSecondary,
            )
        }
    }
}

/** Cinco barras crescentes; as preenchidas até o nível em tangerina. */
@Composable
private fun SignalBars(level: Int) {
    val colors = LensTheme.colors
    Row(verticalAlignment = Alignment.Bottom) {
        listOf(6, 9, 12, 15, 18).forEachIndexed { index, h ->
            Box(
                Modifier
                    .width(3.dp)
                    .height(h.dp)
                    .clip(RoundedCornerShape(2.dp))
                    .background(if (index < level) colors.accent else colors.divider),
            )
            if (index < 4) Spacer(Modifier.width(2.dp))
        }
    }
}

@Composable
fun LensRowDivider() {
    HorizontalDivider(color = LensTheme.colors.divider, thickness = 1.dp)
}

/** Descrição textual da origem do resultado, usada no cabeçalho do resultado. */
@Composable
fun sourceLabel(source: ResultSource): String = when (source) {
    ResultSource.Synthetic -> stringResource(R.string.badge_simulated)
    is ResultSource.Provider -> source.name
}

/**
 * Campo ligado a um valor da sessão sem perder digitação. Cada texto enviado à sessão entra numa fila de
 * eco; quando a sessão devolve um texto da fila, é o eco da própria digitação e o campo não é reescrito
 * (antes, um eco atrasado sobrescrevia caracteres digitados em seguida). Valor externo (aceitar resultado,
 * desfazer, texto compartilhado) não está na fila e substitui o campo.
 */
@Composable
internal fun rememberSessionFieldState(value: String, onChange: (String) -> Unit): TextFieldState {
    val fieldState = rememberTextFieldState(initialText = value)
    val echoes = remember { ArrayDeque<String>() }
    val latestValue by rememberUpdatedState(value)
    val latestOnChange by rememberUpdatedState(onChange)
    LaunchedEffect(value) {
        val index = echoes.indexOf(value)
        if (index >= 0) {
            repeat(index + 1) { echoes.removeFirst() }
            return@LaunchedEffect
        }
        echoes.clear()
        if (fieldState.text.toString() != value) fieldState.edit { replace(0, length, value) }
    }
    LaunchedEffect(fieldState) {
        snapshotFlow { fieldState.text.toString() }.collect { text ->
            if (text != latestValue) {
                echoes.addLast(text)
                latestOnChange(text)
            }
        }
    }
    return fieldState
}
