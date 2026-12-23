package io.github.playertwo1.promptlens.ui

import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalConfiguration

/** Altura de janela, em dp, abaixo da qual o teclado aberto quase não deixa espaço para a tela. */
private const val SHORT_WINDOW_DP = 540

/** Verdadeiro com o teclado aberto numa janela baixa (celular deitado): cabeçalhos dão lugar ao campo. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun keyboardFillsWindow(): Boolean =
    WindowInsets.isImeVisible && LocalConfiguration.current.screenHeightDp < SHORT_WINDOW_DP
