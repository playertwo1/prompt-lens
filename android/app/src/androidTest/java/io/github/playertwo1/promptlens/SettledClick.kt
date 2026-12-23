package io.github.playertwo1.promptlens

import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput

private const val STABLE_MS = 350L
private const val LIMIT_MS = 5_000L

/**
 * Toca só depois de o botão parar de se mover. Em aparelho real o teclado anima fora do relógio do Compose, e
 * o toque calculado no meio da subida cai onde o botão já não está.
 */
internal fun SemanticsNodeInteraction.clickWhenSettled() {
    val limit = System.currentTimeMillis() + LIMIT_MS
    var last: Rect? = null
    var since = System.currentTimeMillis()
    while (System.currentTimeMillis() < limit) {
        val now = fetchSemanticsNode().boundsInRoot
        if (now != last) {
            last = now
            since = System.currentTimeMillis()
        } else if (System.currentTimeMillis() - since >= STABLE_MS) {
            break
        }
        Thread.sleep(40)
    }
    performClick()
}

/**
 * Digita e confere que o texto ficou. O texto injetado não passa pelo teclado; quando o campo acabou de voltar
 * à tela, o teclado do aparelho reinicia a sessão e encerra a composição com o conteúdo antigo, vazio.
 */
internal fun SemanticsNodeInteraction.typeWhenSettled(text: String) {
    val limit = System.currentTimeMillis() + LIMIT_MS
    fun current() = fetchSemanticsNode().config.getOrNull(SemanticsProperties.EditableText)?.text.orEmpty()
    performTextInput(text)
    var since = System.currentTimeMillis()
    while (System.currentTimeMillis() < limit && System.currentTimeMillis() - since < STABLE_MS) {
        Thread.sleep(40)
        if (current().isEmpty()) {
            performTextInput(text)
            since = System.currentTimeMillis()
        }
    }
}
