package io.github.playertwo1.promptlens.ui.components

import androidx.annotation.DrawableRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ProgressIndicatorDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.playertwo1.promptlens.ui.theme.LensTheme

/** Escala de fonte a partir da qual os controles mudam de layout (rótulos empilhados, rolagem). */
internal const val LARGE_FONT_SCALE = 1.3f

/** Título de seção (17 sp, semibold), com ação opcional à direita. */
@Composable
fun LensSectionTitle(text: String, modifier: Modifier = Modifier, action: (@Composable () -> Unit)? = null) {
    Row(
        modifier = modifier.fillMaxWidth().padding(top = 20.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(
            text = text,
            fontSize = 17.sp,
            fontWeight = FontWeight.SemiBold,
            letterSpacing = (-0.3).sp,
            color = LensTheme.colors.text,
            modifier = Modifier.semantics { heading() },
        )
        action?.invoke()
    }
}

/** Legenda de grupo (13 sp, texto secundário). */
@Composable
fun LensCaption(text: String, modifier: Modifier = Modifier, color: Color = LensTheme.colors.textSecondary) {
    Text(text = text, style = LensTheme.type.caption, color = color, modifier = modifier)
}

/** Bloco de ícone de 42 dp usado no início das linhas. Decorativo: o texto da linha nomeia o item. */
@Composable
fun LensTile(
    @DrawableRes icon: Int,
    modifier: Modifier = Modifier,
    tint: Color = LensTheme.colors.text,
    background: Color = LensTheme.colors.navigation,
    size: androidx.compose.ui.unit.Dp = 42.dp,
) {
    Box(
        modifier = modifier
            .size(size)
            .clip(RoundedCornerShape(14.dp))
            .background(background),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            painter = painterResource(icon),
            contentDescription = null,
            tint = tint,
            modifier = Modifier.size(21.dp),
        )
    }
}

/** Nota com barra colorida à esquerda (aviso ou pendência). O texto é anunciado pelo TalkBack. */
@Composable
fun LensNote(
    text: String,
    modifier: Modifier = Modifier,
    borderColor: Color = LensTheme.colors.accent,
    action: (@Composable () -> Unit)? = null,
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .height(IntrinsicSize.Min)
            .clip(RoundedCornerShape(12.dp))
            .background(LensTheme.colors.navigation)
            .semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        Box(Modifier.width(3.dp).fillMaxHeight().background(borderColor))
        Column(
            modifier = Modifier.weight(1f).padding(horizontal = 14.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                text = text,
                style = LensTheme.type.body,
                color = LensTheme.colors.text,
            )
            action?.invoke()
        }
    }
}

/**
 * Barra de progresso: determinada quando [fraction] existe. Indeterminada animada caso contrário; com
 * movimento reduzido do sistema, a indeterminada vira uma barra parcial estática (sem animação).
 */
@Composable
fun LensProgress(fraction: Float?, modifier: Modifier = Modifier) {
    val colors = LensTheme.colors
    val reduceMotion = rememberSystemReduceMotion()
    if (fraction == null && !reduceMotion) {
        LinearProgressIndicator(
            modifier = modifier.fillMaxWidth().height(6.dp).clip(RoundedCornerShape(3.dp)),
            color = colors.accent,
            trackColor = colors.divider,
            strokeCap = ProgressIndicatorDefaults.LinearStrokeCap,
        )
    } else {
        Box(
            modifier = modifier
                .fillMaxWidth()
                .height(6.dp)
                .clip(RoundedCornerShape(3.dp))
                .background(colors.divider),
        ) {
            Box(
                Modifier
                    .fillMaxWidth((fraction ?: STATIC_INDETERMINATE_FRACTION).coerceIn(0f, 1f))
                    .height(6.dp)
                    .background(colors.accent),
            )
        }
    }
}

/** Parte preenchida da barra indeterminada estática (movimento reduzido). */
private const val STATIC_INDETERMINATE_FRACTION = 0.35f

/** Estado vazio honesto: ícone, título e explicação. Sem dados de exemplo. */
@Composable
fun LensEmptyState(
    @DrawableRes icon: Int,
    title: String,
    body: String,
    modifier: Modifier = Modifier,
) {
    val colors = LensTheme.colors
    Column(
        modifier = modifier.fillMaxWidth().padding(top = 48.dp, start = 8.dp, end = 8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        LensTile(icon = icon, tint = colors.textSecondary, size = 56.dp)
        Text(
            text = title,
            style = LensTheme.type.action,
            color = colors.text,
            modifier = Modifier.padding(top = 8.dp),
        )
        Text(
            text = body,
            style = LensTheme.type.body,
            color = colors.textSecondary,
        )
    }
}

/** O TalkBack fala [text] quando ele muda, sem criar um item a mais na navegação. */
fun Modifier.announces(text: String?): Modifier = if (text == null) this else semantics { paneTitle = text }
