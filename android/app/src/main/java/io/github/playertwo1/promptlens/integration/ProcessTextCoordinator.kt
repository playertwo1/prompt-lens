package io.github.playertwo1.promptlens.integration

import android.content.Intent

/**
 * Representa uma entrada validada vinda de `ACTION_PROCESS_TEXT`.
 */
data class ProcessTextRequest(
    val text: String,
    val readOnly: Boolean,
)

/**
 * Resultado da decisão do usuário no painel de `ACTION_PROCESS_TEXT`.
 */
sealed interface ProcessTextOutcome {
    data class Replace(val replacementText: String) : ProcessTextOutcome
    data class CopyOnly(val text: String) : ProcessTextOutcome
    data object Cancelled : ProcessTextOutcome
}

/**
 * Regras puras de validação e retorno para `ACTION_PROCESS_TEXT` (fatia A2a).
 */
object ProcessTextCoordinator {
    const val MAX_TEXT_BYTES = 64 * 1024

    fun parseIntent(
        action: String?,
        mimeType: String?,
        text: CharSequence?,
        readOnlyExtra: Boolean?,
    ): ProcessTextRequest? {
        if (action != Intent.ACTION_PROCESS_TEXT) return null
        if (mimeType != null && mimeType != "text/plain") return null
        val raw = text?.toString() ?: return null
        if (raw.isBlank()) return null
        if (raw.toByteArray(Charsets.UTF_8).size > MAX_TEXT_BYTES) return null
        // A2a.2: Tratar como somente leitura se EXTRA_PROCESS_TEXT_READONLY estiver ausente.
        val readOnly = readOnlyExtra ?: true
        return ProcessTextRequest(text = raw, readOnly = readOnly)
    }

    /**
     * Só permite substituição quando o campo de origem é editável (`!request.readOnly`)
     * e o usuário confirmou explicitamente.
     */
    fun confirmReplace(
        request: ProcessTextRequest,
        improvedText: String,
        confirmedByUser: Boolean,
    ): ProcessTextOutcome {
        if (request.readOnly || !confirmedByUser || improvedText.isBlank()) {
            return ProcessTextOutcome.Cancelled
        }
        return ProcessTextOutcome.Replace(improvedText)
    }
}
