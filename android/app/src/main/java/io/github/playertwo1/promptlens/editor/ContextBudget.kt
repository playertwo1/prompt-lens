package io.github.playertwo1.promptlens.editor

import io.github.playertwo1.promptlens.core.ContextLevel
import io.github.playertwo1.promptlens.core.TokenEncoding
import io.github.playertwo1.promptlens.core.countTokens

/** Níveis da UI (1..5) mapeados à ordem do core: Off, Basic, Standard, Deep, Max. */
const val MIN_CONTEXT_LEVEL = 1
const val MAX_CONTEXT_LEVEL = 5
const val DEFAULT_CONTEXT_LEVEL = 3

/** Nível do core para o número da UI. Fora da faixa é ajustado para a faixa válida. */
fun contextLevelOf(uiLevel: Int): ContextLevel = ContextLevel.entries[uiLevel.coerceIn(MIN_CONTEXT_LEVEL, MAX_CONTEXT_LEVEL) - 1]

/** Orçamento de tokens BPE do nível (ou substituição personalizada). Off = 0. */
fun budgetForLevel(uiLevel: Int, customBudgetTokens: Int? = null): Int = customBudgetTokens ?: contextLevelOf(uiLevel).budget

/** Contagem exata de tokens BPE offline (`o200k_base` por padrão). */
fun estimateTokens(text: String, encoding: TokenEncoding = TokenEncoding.DEFAULT): Int = countTokens(text, encoding)
