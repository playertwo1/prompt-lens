package io.github.playertwo1.promptlens.ui.editor

import io.github.playertwo1.promptlens.editor.ResultSource

/** Rótulo de conta exibido no rodapé do editor. */
sealed interface EditorAccountLabel {
    data object Simulated : EditorAccountLabel
    data class Provider(val name: String) : EditorAccountLabel
    data object None : EditorAccountLabel
}

/** Ação principal exibida no rodapé do editor. */
enum class EditorPrimaryAction {
    ConnectAccount,
    Improve,
}

/** Estado de apresentação puro derivado da origem resolvida e do rascunho. */
data class EditorAccountPresentation(
    val label: EditorAccountLabel,
    val hasConnectedAccount: Boolean,
    val primaryAction: EditorPrimaryAction,
)

/**
 * Mapeia [source], [connectFirst] e [isDraftBlank] para o rótulo de conta e o botão principal do editor.
 * Mostra "Conectar uma conta" sempre que [connectFirst] está ativo e nenhuma conta está conectada,
 * independentemente de o rascunho estar em branco ou preenchido; com conta conectada, mostra "Melhorar".
 */
fun mapEditorAccountPresentation(
    source: ResultSource,
    connectFirst: Boolean,
    isDraftBlank: Boolean,
): EditorAccountPresentation {
    val label = when (source) {
        ResultSource.Synthetic -> EditorAccountLabel.Simulated
        is ResultSource.Provider -> {
            val trimmed = source.name.trim()
            if (trimmed.isNotEmpty()) EditorAccountLabel.Provider(trimmed) else EditorAccountLabel.None
        }
    }
    val hasConnectedAccount = label !is EditorAccountLabel.None
    val primaryAction = if (connectFirst && !hasConnectedAccount) {
        EditorPrimaryAction.ConnectAccount
    } else {
        EditorPrimaryAction.Improve
    }
    return EditorAccountPresentation(
        label = label,
        hasConnectedAccount = hasConnectedAccount,
        primaryAction = primaryAction,
    )
}
