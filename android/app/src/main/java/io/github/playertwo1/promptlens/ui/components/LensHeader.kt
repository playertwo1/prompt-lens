package io.github.playertwo1.promptlens.ui.components

import android.graphics.Bitmap
import android.graphics.Canvas as AndroidCanvas
import android.graphics.drawable.AdaptiveIconDrawable
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.painter.BitmapPainter
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode

/**
 * Carrega o ícone compartilhado [R.mipmap.ic_launcher] como [Painter], suportando
 * [AdaptiveIconDrawable] na API 26+ sem duplicar um bitmap `ic_brand.png`.
 */
@Composable
fun rememberBrandIconPainter(size: Dp = 40.dp): Painter {
    val context = LocalContext.current
    val sizePx = with(LocalDensity.current) { size.roundToPx().coerceAtLeast(1) }
    return remember(context, sizePx) {
        val drawable = ContextCompat.getDrawable(context, R.mipmap.ic_launcher)
        val bitmap = Bitmap.createBitmap(sizePx, sizePx, Bitmap.Config.ARGB_8888)
        if (drawable != null) {
            val canvas = AndroidCanvas(bitmap)
            if (drawable is AdaptiveIconDrawable) {
                val inset = -(sizePx * 0.25f).toInt()
                drawable.background?.apply {
                    setBounds(0, 0, sizePx, sizePx)
                    draw(canvas)
                }
                drawable.foreground?.apply {
                    setBounds(inset, inset, sizePx - inset, sizePx - inset)
                    draw(canvas)
                }
            } else {
                drawable.setBounds(0, 0, sizePx, sizePx)
                drawable.draw(canvas)
            }
        }
        BitmapPainter(bitmap.asImageBitmap())
    }
}

/** Abre a lista de conversas a partir de qualquer cabeçalho. Nulo fora da navegação do app. */
val LocalOpenHistory = staticCompositionLocalOf<(() -> Unit)?> { null }

/** Cabeçalho da raiz: marca, nome e ações globais. */
@Composable
fun LensBrandHeader(
    onOpenSettings: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LensTheme.colors
    Row(
        modifier = modifier
            .fillMaxWidth()
            .height(56.dp)
            .padding(start = 10.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Image(
            painter = rememberBrandIconPainter(40.dp),
            contentDescription = null,
            modifier = Modifier
                .padding(start = 6.dp, end = 7.dp)
                .size(40.dp)
                .clip(RoundedCornerShape(12.dp)),
        )
        Text(
            text = stringResource(R.string.app_name),
            style = LensTheme.type.appName,
            color = colors.text,
            modifier = Modifier.weight(1f),
        )
        HistoryAction()
        LensIconButton(
            painter = painterResource(R.drawable.ic_nav_settings),
            contentDescription = stringResource(R.string.action_open_settings),
            onClick = onOpenSettings,
            tint = colors.text,
        )
    }
}

@Composable
private fun HistoryAction() {
    val open = LocalOpenHistory.current ?: return
    LensIconButton(
        painter = painterResource(R.drawable.ic_clock),
        contentDescription = stringResource(R.string.action_open_history),
        onClick = open,
        tint = LensTheme.colors.text,
    )
}

/** Cabeçalho de tela empilhada: voltar, nome da área e ações. [onBack] sempre volta uma tela. */
@Composable
fun LensSubHeader(
    title: String,
    onBack: () -> Unit,
    onOpenSettings: () -> Unit,
    modifier: Modifier = Modifier,
    backDescription: String = stringResource(R.string.action_back),
) {
    val colors = LensTheme.colors
    Row(
        modifier = modifier
            .fillMaxWidth()
            .height(56.dp)
            .padding(start = 6.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LensIconButton(
            painter = painterResource(R.drawable.ic_back),
            contentDescription = backDescription,
            onClick = onBack,
            tint = colors.text,
        )
        Text(
            text = title,
            style = LensTheme.type.action,
            color = colors.textSecondary,
            modifier = Modifier.weight(1f).padding(start = 2.dp),
            maxLines = 1,
        )
        HistoryAction()
        LensIconButton(
            painter = painterResource(R.drawable.ic_nav_settings),
            contentDescription = stringResource(R.string.action_open_settings),
            onClick = onOpenSettings,
            tint = colors.text,
        )
    }
}

@LensPreviews
@Composable
private fun LensBrandHeaderPreview() {
    PromptLensTheme(mode = ThemeMode.System) {
        LensBrandHeader(onOpenSettings = {})
    }
}
