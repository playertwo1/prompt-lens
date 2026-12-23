package io.github.playertwo1.promptlens.ui.library

import io.github.playertwo1.promptlens.core.MAX_QUICK_TEXT_CHARS
import io.github.playertwo1.promptlens.core.MAX_QUICK_TITLE_CHARS
import io.github.playertwo1.promptlens.core.QuickPrompt
import io.github.playertwo1.promptlens.library.LibraryState
import io.github.playertwo1.promptlens.navigation.LensRoutes

/** Grade fixa de 4x2 para os slots 1..8 no seletor de atalho do editor de prompt. */
internal val PROMPT_SLOT_GRID_ROWS: List<List<Int>> = listOf(
    listOf(1, 2, 3, 4),
    listOf(5, 6, 7, 8),
)

/** Conta code points Unicode, espelhando `charCount()`/`takeChars()` usados em `sanitizeLibrary`. */
internal fun unicodeCharCount(text: CharSequence): Int = Character.codePointCount(text, 0, text.length)

/** Resultado da validação de tamanho e preenchimento do rascunho de prompt rápido. */
internal data class PromptDraftValidation(
    val titleCount: Int,
    val textCount: Int,
    val titleTooLong: Boolean,
    val textTooLong: Boolean,
    val canSave: Boolean,
)

internal fun validatePromptDraft(title: CharSequence, text: CharSequence): PromptDraftValidation {
    val titleCount = unicodeCharCount(title)
    val textCount = unicodeCharCount(text)
    val titleTooLong = titleCount > MAX_QUICK_TITLE_CHARS
    val textTooLong = textCount > MAX_QUICK_TEXT_CHARS
    val canSave = title.isNotBlank() && text.isNotBlank() && !titleTooLong && !textTooLong
    return PromptDraftValidation(
        titleCount = titleCount,
        textCount = textCount,
        titleTooLong = titleTooLong,
        textTooLong = textTooLong,
        canSave = canSave,
    )
}

/** Estado de carregamento do editor de prompt antes de hidratar os campos. */
internal sealed interface PromptEditorLoadState {
    data object Loading : PromptEditorLoadState
    data object Missing : PromptEditorLoadState
    data class Ready(val existing: QuickPrompt?, val initialSlot: Int) : PromptEditorLoadState
}

internal fun resolvePromptEditorLoadState(
    state: LibraryState,
    promptId: String,
    initialSlot: Int?,
): PromptEditorLoadState {
    val isNew = promptId == LensRoutes.NEW_PROMPT_ID
    if (!isNew && !state.loaded) return PromptEditorLoadState.Loading
    val existing = if (isNew) null else state.quick.prompts.firstOrNull { it.id == promptId }
    if (!isNew && existing == null) return PromptEditorLoadState.Missing
    return PromptEditorLoadState.Ready(
        existing = existing,
        initialSlot = existing?.pinSlot ?: initialSlot ?: 0,
    )
}

/** Cria uma cópia do prompt com o texto vivo do editor para expansão de variáveis ao inserir. */
internal fun buildLiveQuickPrompt(existing: QuickPrompt, draftText: CharSequence): QuickPrompt =
    existing.copy(text = draftText.toString())
