package io.github.playertwo1.promptlens.overlay

import io.github.playertwo1.promptlens.editor.ImproveState

/** Estado da melhoria mostrado no balão e na notificação. Não contém conteúdo do rascunho. */
enum class OverlayActivity { Idle, Running, Done, Failed }

fun ImproveState.toOverlayActivity(): OverlayActivity = when (this) {
    ImproveState.Idle -> OverlayActivity.Idle
    is ImproveState.Running -> OverlayActivity.Running
    is ImproveState.Done -> OverlayActivity.Done
    is ImproveState.Failed -> OverlayActivity.Failed
}
