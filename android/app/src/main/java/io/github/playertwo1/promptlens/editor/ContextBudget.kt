package io.github.playertwo1.promptlens.editor

import io.github.playertwo1.promptlens.core.ContextLevel

/** Níveis da UI (1..5) mapeados à ordem do core: Off, Basic, Standard, Deep, Max. */
const val MIN_CONTEXT_LEVEL = 1
const val MAX_CONTEXT_LEVEL = 5
const val DEFAULT_CONTEXT_LEVEL = 3

/** Nível do core para o número da UI. Fora da faixa é ajustado para a faixa válida. */
fun contextLevelOf(uiLevel: Int): ContextLevel =
    ContextLevel.entries[uiLevel.coerceIn(MIN_CONTEXT_LEVEL, MAX_CONTEXT_LEVEL) - 1]

/** Orçamento de caracteres do nível (o core conta caracteres, não tokens). Off = 0. */
fun budgetForLevel(uiLevel: Int): Int = contextLevelOf(uiLevel).budget

/** Estimativa grosseira (cerca de 4 caracteres por token). Serve só para exibição. */
fun estimateTokens(text: String): Int = (text.length + 3) / 4
