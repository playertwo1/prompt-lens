package io.github.playertwo1.promptlens.overlay

enum class OverlayTab { Improve, Agent }

/**
 * Estado do balão, sem Android. Recolhido = só a lente. Expandido = painel com [tab].
 * [imeVisible] vem da janela; [hiddenByApp] é verdadeiro enquanto o MainActivity está visível.
 */
data class OverlayPanelState(
    val expanded: Boolean = false,
    val tab: OverlayTab = OverlayTab.Improve,
    val imeVisible: Boolean = false,
    val hiddenByApp: Boolean = false,
    val hiddenByPicker: Boolean = false,
)

/** O que a tecla Voltar deve fazer, decidido de forma pura para ser testado. */
enum class BackAction { HideKeyboard, Collapse, PassThrough }

/** Toque na lente expande só se ela estiver recolhida e visível. */
fun OverlayPanelState.onLensTap(): OverlayPanelState =
    if (expanded || hiddenByApp || hiddenByPicker) this else copy(expanded = true)

fun OverlayPanelState.expand(): OverlayPanelState =
    if (expanded || hiddenByApp || hiddenByPicker) this else copy(expanded = true)

/** Recolhe e fecha o teclado: sem painel não há campo com foco. A aba fica como estava. */
fun OverlayPanelState.collapse(): OverlayPanelState =
    if (!expanded && !imeVisible) this else copy(expanded = false, imeVisible = false)

fun OverlayPanelState.selectTab(tab: OverlayTab): OverlayPanelState =
    if (this.tab == tab) this else copy(tab = tab)

fun OverlayPanelState.withIme(visible: Boolean): OverlayPanelState =
    if (imeVisible == visible) this else copy(imeVisible = visible)

/** Ocultar fecha o painel. Mostrar não expande sozinho: o usuário decide. */
fun OverlayPanelState.withHiddenByApp(hidden: Boolean): OverlayPanelState {
    if (hiddenByApp == hidden) return this
    return if (hidden) copy(hiddenByApp = true, expanded = false, imeVisible = false) else copy(hiddenByApp = false)
}

/** Oculta temporariamente enquanto o seletor do balão está aberto, preservando [expanded] e [tab]. */
fun OverlayPanelState.withHiddenByPicker(hidden: Boolean): OverlayPanelState {
    if (hiddenByPicker == hidden) return this
    return copy(hiddenByPicker = hidden, imeVisible = if (hidden) false else imeVisible)
}

/** Voltar: primeiro fecha o teclado, depois recolhe. Recolhido, a tecla segue para o app de baixo. */
fun OverlayPanelState.backAction(): BackAction = when {
    !expanded -> BackAction.PassThrough
    imeVisible -> BackAction.HideKeyboard
    else -> BackAction.Collapse
}
