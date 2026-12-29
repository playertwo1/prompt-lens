package io.github.playertwo1.promptlens.skills

/**
 * Gerencia limites reais para envio à IA em Skills, preservando informações relevantes em textos
 * muito longos por condensação estruturada por seção em vez de falhar com erro de tamanho.
 */
object SkillTextCondenser {
    /** Limite de segurança de importação para evitar esgotamento de memória ou disco (~512 KB de texto). */
    const val MAX_IMPORT_CHARS: Int = 512_000

    /** Janela segura para o texto do pedido/registro enviado em uma única chamada ao modelo (~25k tokens). */
    const val SAFE_MODEL_CHARS: Int = 100_000

    /** Janela segura para instruções de uma skill importada no prompt de sistema. */
    const val SAFE_SKILL_INSTRUCTIONS_CHARS: Int = 64_000

    /** Tamanho alvo de cada bloco ao dividir texto muito longo para processamento em etapas. */
    const val DEFAULT_CHUNK_CHARS: Int = 24_000

    private const val MIN_BLOCK_BUDGET = 120

    private val SIGNAL_LINE = Regex(
        """(?i)^\s*(#{1,6}\s+|[-*•]\s+|\d+[.)]\s+|\*\*.*\*\*:|\b(objetivo|goal|contexto|context|regra|rule|restri[cç][aã]o|constraint|crit[eé]rio|criteria|aceite|sa[ií]da|output|formato|format|deve|nunca|sempre|obrigat[oó]rio|proibido|must|never|always|required|important|warning|aten[cç][aã]o)\b)""",
    )

    /**
     * Se [text] couber em [maxChars], devolve inalterado.
     * Caso contrário, preserva seções, cabeçalhos, linhas de alto sinal (regras, listas, critérios),
     * início e fim do texto, garantindo `result.length <= maxChars`.
     */
    fun condenseForBudget(text: String, maxChars: Int): String {
        val clean = text.replace("\r\n", "\n").replace("\r", "\n")
        return when {
            maxChars <= 0 -> ""
            clean.length <= maxChars -> clean
            else -> {
                val notice = buildNotice(originalChars = clean.length, targetChars = maxChars)
                val available = maxChars - notice.length - 2
                if (available <= MIN_BLOCK_BUDGET) {
                    clean.takeSafe(maxChars)
                } else {
                    condenseWithinBudget(clean, available, notice, maxChars)
                }
            }
        }
    }

    private fun condenseWithinBudget(clean: String, available: Int, notice: String, maxChars: Int): String {
        val blocks = splitBlocks(clean)
        val fitted = if (blocks.size <= 1) {
            buildHeadAndTail(clean, available)
        } else {
            val weights = blocks.mapIndexed { index, block ->
                block.length.toDouble() * if (index == 0 || index == blocks.lastIndex) 1.3 else 1.0
            }
            val totalWeight = weights.sum().coerceAtLeast(1.0)
            val separatorOverhead = (blocks.size - 1) * 2
            val bodyBudget = (available - separatorOverhead).coerceAtLeast(MIN_BLOCK_BUDGET)
            // Mantém abertura e fechamento com leve prioridade sem estourar o orçamento total.
            val joined = blocks.mapIndexed { index, block ->
                val share = ((weights[index] / totalWeight) * bodyBudget).toInt()
                val budget = share.coerceAtLeast(MIN_BLOCK_BUDGET.coerceAtMost(block.length))
                condenseBlock(block, budget)
            }.joinToString("\n\n")
            if (joined.length <= available) joined else buildHeadAndTail(joined, available)
        }
        return (fitted.trimEnd() + "\n\n" + notice).takeSafe(maxChars)
    }

    /** Divide texto longo em blocos coerentes por parágrafo/linha, respeitando [chunkChars]. */
    fun splitIntoChunks(text: String, chunkChars: Int = DEFAULT_CHUNK_CHARS): List<String> {
        val clean = text.replace("\r\n", "\n").replace("\r", "\n").trim()
        if (clean.isEmpty()) return emptyList()
        val limit = chunkChars.coerceAtLeast(1)
        if (clean.length <= limit) return listOf(clean)

        val chunks = mutableListOf<String>()
        val current = StringBuilder()
        val paragraphs = clean.split(Regex("\n{2,}"))

        fun flush() {
            if (current.isNotEmpty()) {
                chunks += current.toString().trim()
                current.clear()
            }
        }

        for (rawParagraph in paragraphs) {
            val paragraph = rawParagraph.trim()
            if (paragraph.isEmpty()) {
                // ignore blank paragraph
            } else if (paragraph.length > limit) {
                flush()
                var start = 0
                while (start < paragraph.length) {
                    var end = (start + limit).coerceAtMost(paragraph.length)
                    if (end < paragraph.length) {
                        val breakAt = paragraph.lastIndexOf('\n', end - 1)
                            .takeIf { it > start + limit / 2 }
                            ?: paragraph.lastIndexOf(' ', end - 1).takeIf { it > start + limit / 2 }
                            ?: end
                        end = safeEndIndex(paragraph, breakAt)
                    }
                    val slice = paragraph.substring(start, end).trim()
                    if (slice.isNotEmpty()) chunks += slice
                    start = end
                }
            } else {
                val needed = if (current.isEmpty()) paragraph.length else current.length + 2 + paragraph.length
                if (needed > limit) {
                    flush()
                }
                if (current.isNotEmpty()) current.append("\n\n")
                current.append(paragraph)
            }
        }
        flush()
        return chunks
    }

    /**
     * Garante que a saída final de uma skill de documento esteja estruturada como Markdown (`.md`)
     * pronto para uso. Se já houver estrutura com cabeçalho Markdown, mantém o texto limpo.
     */
    fun ensureStructuredMarkdown(
        output: String,
        title: String,
        openHeading: String? = null,
        openItems: List<String> = emptyList(),
    ): String {
        val trimmed = output.trim()
        val hasHeading = trimmed.lineSequence().any { it.trimStart().startsWith("#") }
        val base = when {
            trimmed.isEmpty() -> "# ${title.ifBlank { "Documento" }}"
            hasHeading -> trimmed
            else -> "# ${title.ifBlank { "Documento" }}\n\n$trimmed"
        }
        val heading = openHeading?.trim().orEmpty()
        val missing = openItems
            .map { it.trim() }
            .filter { it.isNotEmpty() && !base.contains(it, ignoreCase = true) }
            .distinct()
        if (heading.isEmpty() || missing.isEmpty()) return base
        return "$base\n\n## $heading\n" + missing.joinToString("\n") { "- $it" }
    }

    private fun splitBlocks(text: String): List<String> {
        val lines = text.lines()
        val blocks = mutableListOf<String>()
        val current = mutableListOf<String>()
        for (line in lines) {
            val isHeading = line.trimStart().startsWith("#") && current.isNotEmpty()
            if (isHeading) {
                val block = current.joinToString("\n").trim()
                if (block.isNotEmpty()) blocks += block
                current.clear()
            }
            current += line
        }
        val tail = current.joinToString("\n").trim()
        if (tail.isNotEmpty()) blocks += tail
        if (blocks.size > 1) return blocks
        return text.split(Regex("\n{2,}")).map { it.trim() }.filter { it.isNotEmpty() }
    }

    private fun condenseBlock(block: String, budget: Int): String {
        if (block.length <= budget) return block
        val lines = block.lines().map { it.trimEnd() }.filter { it.isNotBlank() }
        if (lines.isEmpty()) return ""
        val first = lines.first()
        val last = lines.last().takeIf { lines.size > 1 }
        val lead = lines.getOrNull(1)?.takeIf { lines.size > 2 }
        val signals = signalLines(lines, hasLead = lead != null, hasLast = last != null)

        val out = StringBuilder()
        fun tryAppend(line: String): Boolean {
            val sep = if (out.isEmpty()) 0 else 1
            if (out.length + sep + line.length > budget) return false
            if (out.isNotEmpty()) out.append('\n')
            out.append(line)
            return true
        }

        if (!tryAppend(first)) return first.takeSafe(budget)
        lead?.let { tryAppend(it) }
        val omitted = appendSignals(signals, ::tryAppend)
        appendTailLine(last, omitted, budget, out, ::tryAppend)
        return out.toString().takeSafe(budget)
    }

    private fun signalLines(lines: List<String>, hasLead: Boolean, hasLast: Boolean): List<String> {
        val start = if (hasLead) 2 else 1
        val end = if (hasLast) lines.size - 1 else lines.size
        return if (start < end) lines.subList(start, end).filter { SIGNAL_LINE.containsMatchIn(it) } else emptyList()
    }

    private fun appendSignals(signals: List<String>, tryAppend: (String) -> Boolean): Boolean {
        for (line in signals) {
            if (!tryAppend(line)) return true
        }
        return false
    }

    private fun appendTailLine(
        last: String?,
        omitted: Boolean,
        budget: Int,
        out: StringBuilder,
        tryAppend: (String) -> Boolean,
    ) {
        if (last == null) return
        val marker = "[...]"
        val remaining = budget - out.length - (if (omitted) marker.length + 2 else 1)
        if (remaining >= last.length) {
            if (omitted) tryAppend(marker)
            tryAppend(last)
        } else if (omitted) {
            tryAppend(marker)
        }
    }

    private fun buildHeadAndTail(text: String, budget: Int): String {
        val marker = "\n\n[... trecho intermediário condensado ...]\n\n"
        if (budget <= marker.length + 40) return text.takeSafe(budget)
        val headBudget = ((budget - marker.length) * 0.65).toInt()
        val tailBudget = budget - marker.length - headBudget
        val head = text.takeSafe(headBudget).trimEnd()
        val tailStart = safeStartIndex(text, (text.length - tailBudget).coerceAtLeast(head.length))
        val tail = text.substring(tailStart).trimStart()
        return head + marker + tail
    }

    private fun buildNotice(originalChars: Int, targetChars: Int): String = "[Texto longo condensado para caber na janela segura: $originalChars → ~$targetChars caracteres; cabeçalhos, regras e seções principais preservados.]"

    private fun String.takeSafe(limit: Int): String = substring(0, safeEndIndex(this, limit.coerceIn(0, length)))

    private fun safeEndIndex(text: String, index: Int): Int {
        var i = index.coerceIn(0, text.length)
        if (i in 1 until text.length && text[i - 1].isHighSurrogate() && text[i].isLowSurrogate()) {
            i--
        }
        return i
    }

    private fun safeStartIndex(text: String, index: Int): Int {
        var i = index.coerceIn(0, text.length)
        if (i in 1 until text.length && text[i].isLowSurrogate() && text[i - 1].isHighSurrogate()) {
            i++
        }
        return i
    }
}
