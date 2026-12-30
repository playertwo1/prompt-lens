package io.github.playertwo1.promptlens.ui.screens

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.components.LensMotion
import io.github.playertwo1.promptlens.ui.components.drawIris
import io.github.playertwo1.promptlens.ui.components.rememberDeviceReduceMotion
import io.github.playertwo1.promptlens.ui.components.rememberSystemReduceMotion
import io.github.playertwo1.promptlens.ui.theme.DarkLensColors
import io.github.playertwo1.promptlens.ui.theme.LensBrand
import io.github.playertwo1.promptlens.ui.theme.LensColors
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import io.github.playertwo1.promptlens.ui.theme.LightLensColors
import io.github.playertwo1.promptlens.ui.theme.ThemeMode

/** Tema como três cartões nas próprias cores; a íris abre no escolhido. */
@Composable
internal fun ThemeTiles(mode: ThemeMode, onSelect: (ThemeMode) -> Unit, modifier: Modifier = Modifier) {
    if (LocalDensity.current.fontScale > FITS_SCALE) {
        // Fonte ampliada: um cartão por linha, para o nome do tema não ser quebrado no meio.
        Column(modifier.fillMaxWidth().selectableGroup(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            ThemeMode.entries.forEach { option ->
                ThemeTile(option, selected = option == mode, onSelect = { onSelect(option) }, modifier = Modifier.fillMaxWidth(), low = true)
            }
        }
        return
    }
    Row(modifier.fillMaxWidth().selectableGroup(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        ThemeMode.entries.forEach { option ->
            ThemeTile(option, selected = option == mode, onSelect = { onSelect(option) }, modifier = Modifier.weight(1f))
        }
    }
}

@Composable
private fun ThemeTile(option: ThemeMode, selected: Boolean, onSelect: () -> Unit, modifier: Modifier, low: Boolean = false) {
    val shape = RoundedCornerShape(26.dp)
    val tile: LensColors = when (option) {
        ThemeMode.System -> LensTheme.colors
        ThemeMode.Light -> LightLensColors
        ThemeMode.Dark -> DarkLensColors
    }
    val hole by animateFloatAsState(
        if (selected) OPEN else CLOSED,
        LensMotion.irisSpec(rememberSystemReduceMotion()),
        label = "theme_hole",
    )
    val path = remember { Path() }
    Box(
        modifier = modifier
            .heightIn(min = if (low) 72.dp else 128.dp)
            .clip(shape)
            .background(if (option == ThemeMode.System) tile.surface else tile.background)
            .border(if (selected) 3.dp else 1.dp, if (selected) LensBrand.Orange else LensTheme.colors.divider, shape)
            .selectable(selected = selected, role = Role.RadioButton, onClick = onSelect),
    ) {
        Canvas(Modifier.align(Alignment.TopEnd).offset(x = 20.dp, y = (-20).dp).size(92.dp)) {
            val radius = size.minDimension / 2
            drawIris(radius, radius * hole.coerceIn(0f, 1f), hole * TURN, path)
        }
        Text(
            text = stringResource(themeLabel(option)),
            style = LensTheme.type.action,
            color = tile.text,
            modifier = Modifier.align(Alignment.BottomStart).padding(start = 14.dp, end = 8.dp, top = if (low) 14.dp else 82.dp, bottom = 12.dp),
        )
    }
}

private const val OPEN = 0.62f
private const val CLOSED = 0.12f
private const val TURN = 120f

/** Movimento reduzido. Se o aparelho já pede, a chave fica ligada e travada: o app nunca o contraria. */
@Composable
internal fun ReduceMotionRow(checked: Boolean, onChange: (Boolean) -> Unit) {
    val colors = LensTheme.colors
    val device = rememberDeviceReduceMotion()
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .toggleable(value = checked || device, enabled = !device, role = Role.Switch, onValueChange = onChange)
            .padding(vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(text = stringResource(R.string.settings_reduce_motion), style = LensTheme.type.action, color = colors.text)
            Text(
                text = stringResource(if (device) R.string.settings_reduce_motion_device else R.string.settings_reduce_motion_detail),
                style = LensTheme.type.caption,
                color = colors.textSecondary,
            )
        }
        Switch(
            checked = checked || device,
            onCheckedChange = null,
            enabled = !device,
            colors = SwitchDefaults.colors(checkedTrackColor = LensBrand.Orange, checkedThumbColor = LensBrand.Ink),
        )
    }
}

/** Balão em destaque: leva à tela que liga, desliga e explica. */
@Composable
internal fun BubbleCard(supporting: String, running: Boolean, onClick: () -> Unit) {
    val hole by animateFloatAsState(
        if (running) OPEN else CLOSED,
        LensMotion.irisSpec(rememberSystemReduceMotion()),
        label = "bubble_card_hole",
    )
    val path = remember { Path() }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 82.dp)
            .clip(RoundedCornerShape(30.dp))
            .background(LensBrand.Orange)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 20.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Canvas(Modifier.size(52.dp)) {
            val radius = size.minDimension / 2
            drawCircle(LensBrand.Ink, radius)
            drawIris(radius * RIM, radius * RIM * hole.coerceIn(0f, 1f), hole * TURN, path)
        }
        Column(Modifier.weight(1f)) {
            Text(text = stringResource(R.string.settings_bubble), style = LensTheme.type.appName, color = LensBrand.Ink)
            Text(text = supporting, style = LensTheme.type.caption, color = LensBrand.Ink)
        }
    }
}

private const val RIM = 0.86f

/** Abertura da íris para um prazo de guarda: quanto mais tempo guardado, mais aberta. */
internal fun retentionHole(days: Int): Float = when {
    days <= 0 -> 0.9f
    days <= 30 -> 0.42f
    days <= 90 -> 0.56f
    else -> 0.72f
}

/** Prazo escolhido no furo da íris. O texto cabe no menor furo com fonte normal; ampliada, ele vai abaixo. */
@Composable
internal fun RetentionIris(days: Int, label: String, modifier: Modifier = Modifier) {
    val hole by animateFloatAsState(retentionHole(days), LensMotion.irisSpec(rememberSystemReduceMotion()), label = "retention_hole")
    val large = LocalDensity.current.fontScale > FITS_SCALE
    val path = remember { Path() }
    Column(modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
        Box(contentAlignment = Alignment.Center) {
            Canvas(Modifier.size(240.dp)) {
                val radius = size.minDimension / 2
                drawIris(radius, radius * hole.coerceIn(0f, 1f), hole * TURN, path)
            }
            if (!large) Text(text = label, style = LensTheme.type.appName, color = LensTheme.colors.text)
        }
        if (large) {
            Text(text = label, style = LensTheme.type.title, color = LensTheme.colors.text, modifier = Modifier.padding(top = 10.dp))
        }
    }
}

private const val FITS_SCALE = 1.3f
