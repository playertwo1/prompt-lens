package io.github.playertwo1.promptlens.ime

import android.text.InputType

/**
 * Controlador puro de substituição segura para o teclado opcional `PromptLensImeService` (fatia A2b).
 *
 * Regras:
 * - Bloqueia qualquer ação de IA em campos de senha ou sensíveis.
 * - Nunca aplica `commitText` automaticamente: exige prévia e confirmação explícita.
 * - Associa a prévia ao token da sessão de entrada; mudanças de campo/seleção invalidam a prévia.
 * - Permite desfazer restaurando o texto original.
 */
class ImeReplacementController {

    data class PendingPreview(
        val sessionToken: Long,
        val originalText: String,
        val proposedText: String,
    )

    data class AppliedReplacement(
        val sessionToken: Long,
        val originalText: String,
        val appliedText: String,
    )

    sealed interface CommitResult {
        data class Committed(val text: String) : CommitResult
        data class Rejected(val reason: String) : CommitResult
    }

    private var activeSessionToken: Long = 0L
    private var fieldBlocked: Boolean = false
    private var pendingPreview: PendingPreview? = null
    private var lastApplied: AppliedReplacement? = null

    fun onStartInput(sessionToken: Long, inputType: Int) {
        activeSessionToken = sessionToken
        fieldBlocked = isPasswordOrSensitiveInput(inputType)
        pendingPreview = null
        lastApplied = null
    }

    fun onSelectionChanged(newSessionToken: Long) {
        if (newSessionToken != activeSessionToken) {
            pendingPreview = null
        }
    }

    fun isFieldBlocked(): Boolean = fieldBlocked

    fun currentPreview(): PendingPreview? = pendingPreview

    fun preparePreview(
        sessionToken: Long,
        originalText: String,
        proposedText: String,
    ): Boolean {
        if (fieldBlocked) return false
        if (sessionToken != activeSessionToken) return false
        if (originalText.isBlank() || proposedText.isBlank()) return false
        pendingPreview = PendingPreview(
            sessionToken = sessionToken,
            originalText = originalText,
            proposedText = proposedText,
        )
        return true
    }

    /**
     * Só retorna [CommitResult.Committed] após confirmação explícita do usuário e se a sessão ainda for válida.
     */
    fun confirmReplacement(
        sessionToken: Long,
        confirmedByUser: Boolean,
        commitAction: (String) -> Boolean,
    ): CommitResult {
        if (fieldBlocked) return CommitResult.Rejected("password_field_blocked")
        if (!confirmedByUser) return CommitResult.Rejected("not_confirmed")
        val preview = pendingPreview ?: return CommitResult.Rejected("no_pending_preview")
        if (preview.sessionToken != activeSessionToken || sessionToken != activeSessionToken) {
            pendingPreview = null
            return CommitResult.Rejected("stale_session")
        }
        val committed = commitAction(preview.proposedText)
        if (!committed) return CommitResult.Rejected("input_connection_rejected")
        pendingPreview = null
        lastApplied = AppliedReplacement(
            sessionToken = sessionToken,
            originalText = preview.originalText,
            appliedText = preview.proposedText,
        )
        return CommitResult.Committed(preview.proposedText)
    }

    fun undoReplacement(
        sessionToken: Long,
        commitAction: (String) -> Boolean,
    ): CommitResult {
        val applied = lastApplied ?: return CommitResult.Rejected("nothing_to_undo")
        if (applied.sessionToken != activeSessionToken || sessionToken != activeSessionToken) {
            return CommitResult.Rejected("stale_session")
        }
        val restored = commitAction(applied.originalText)
        if (!restored) return CommitResult.Rejected("input_connection_rejected")
        lastApplied = null
        return CommitResult.Committed(applied.originalText)
    }

    companion object {
        fun isPasswordOrSensitiveInput(inputType: Int): Boolean {
            val klass = inputType and InputType.TYPE_MASK_CLASS
            val variation = inputType and InputType.TYPE_MASK_VARIATION
            return when (klass) {
                InputType.TYPE_CLASS_TEXT ->
                    variation == InputType.TYPE_TEXT_VARIATION_PASSWORD ||
                        variation == InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD ||
                        variation == InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
                InputType.TYPE_CLASS_NUMBER -> variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD
                else -> false
            }
        }
    }
}
