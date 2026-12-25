package io.github.playertwo1.promptlens.swarm

import java.util.regex.Pattern

/**
 * Redação incremental por janela deslizante para texto em streaming.
 *
 * Mantém um prefixo já redigido e estável ([settled]) e reexamina apenas uma janela final limitada
 * ([pending]) a cada atualização parcial, mantendo o custo total linear O(L) em vez de O(L^2).
 * Blocos PEM de chave privada abertos (`-----BEGIN ... PRIVATE KEY-----` sem o respectivo `END`)
 * ficam retidos na janela ativa até fecharem para que nenhuma linha do corpo vaze durante o stream.
 */
internal class StreamingRedactor {
    private val settled = StringBuilder()
    private val pending = StringBuilder()

    var totalLen: Int = 0
        private set

    fun push(piece: String) {
        pending.append(piece)
        totalLen += piece.length
    }

    /**
     * Atualiza a janela deslizante e devolve a prévia completa mascarada.
     * Se [redact] falhar (devolver `null`), não avança [settled] e devolve `null` (fail-closed).
     */
    fun redactPreview(redact: (String) -> String?): String? {
        if (pending.length >= SETTLE_THRESHOLD) {
            val pendingStr = pending.toString()
            var maxSplit = (pendingStr.length - WINDOW_OVERLAP).coerceAtLeast(0)
            openPemStart(pendingStr)?.let { pemStart ->
                if (pemStart < maxSplit) maxSplit = pemStart
            }
            val split = findSafeSplit(pendingStr, maxSplit)
            if (split > 0) {
                val maskedPrefix = redact(pendingStr.substring(0, split)) ?: return null
                settled.append(maskedPrefix)
                pending.delete(0, split)
            }
        }
        val maskedTail = redact(pending.toString()) ?: return null
        return buildString(settled.length + maskedTail.length) {
            append(settled)
            append(maskedTail)
        }
    }

    companion object {
        /** Margem mantida na janela ativa para cobrir segredos partidos entre pedaços do stream. */
        const val WINDOW_OVERLAP = 512

        /** Quando a janela ativa atinge este tamanho, o prefixo seguro é fixado em [settled]. */
        const val SETTLE_THRESHOLD = 768

        private val PEM_BEGIN: Pattern = Pattern.compile("-----BEGIN [A-Z ]*PRIVATE KEY-----")
        private val PEM_END: Pattern = Pattern.compile("-----END [A-Z ]*PRIVATE KEY-----")

        /**
         * Se houver um bloco `-----BEGIN ... PRIVATE KEY-----` ainda sem fechamento em [text],
         * devolve o índice do início da linha onde ele começa.
         */
        private fun openPemStart(text: String): Int? {
            val beginMatcher = PEM_BEGIN.matcher(text)
            var lastStart = -1
            var lastEnd = -1
            while (beginMatcher.find()) {
                lastStart = beginMatcher.start()
                lastEnd = beginMatcher.end()
            }
            if (lastStart < 0) return null
            val endMatcher = PEM_END.matcher(text)
            if (endMatcher.find(lastEnd)) return null
            val prevNl = text.lastIndexOf('\n', (lastStart - 1).coerceAtLeast(0))
            return if (lastStart == 0 || prevNl < 0) 0 else prevNl + 1
        }

        /**
         * Escolhe um ponto de corte `<= maxSplit` evitando cortar pares substitutos UTF-16 e
         * preferindo quebra de linha que não encerre uma atribuição (`:` ou `=`), depois espaço
         * em branco, e por último [maxSplit].
         */
        private fun findSafeSplit(text: String, maxSplit: Int): Int {
            if (maxSplit <= 0) return 0
            var bound = maxSplit.coerceAtMost(text.length)
            if (bound > 0 && bound < text.length && Character.isHighSurrogate(text[bound - 1])) {
                bound -= 1
            }
            if (bound <= 0) return 0

            findNonAssignmentNewline(text, bound)?.let { return it }
            for (i in bound - 1 downTo 0) {
                if (isAsciiWhitespace(text[i])) return i + 1
            }
            return bound
        }

        private fun findNonAssignmentNewline(text: String, bound: Int): Int? {
            var searchEnd = bound
            while (searchEnd > 0) {
                val nl = text.lastIndexOf('\n', searchEnd - 1)
                if (nl < 0) return null
                var endBefore = nl
                while (endBefore > 0 && isInlineWhitespace(text[endBefore - 1])) {
                    endBefore--
                }
                val lastChar = if (endBefore > 0) text[endBefore - 1] else '\u0000'
                if (lastChar != ':' && lastChar != '=') {
                    return nl + 1
                }
                searchEnd = nl
            }
            return null
        }

        private fun isInlineWhitespace(c: Char): Boolean = c == ' ' || c == '\t' || c == '\r'

        private fun isAsciiWhitespace(c: Char): Boolean = isInlineWhitespace(c) || c == '\n'
    }
}
