package io.github.playertwo1.promptlens.sources

/** Tamanho em que um parágrafo sem quebras vira mais de um trecho, para a escolha continuar útil. */
private const val MAX_EXCERPT_CHARS = 1_200
private const val GAP = "[…]"

/** Divide o texto em trechos selecionáveis: parágrafos, e linhas quando o parágrafo é longo demais. */
fun excerptsOf(text: String): List<String> = text.replace("\r\n", "\n").removePrefix("\uFEFF")
    .split(Regex("\n[ \t]*\n+"))
    .flatMap { paragraph -> if (paragraph.length <= MAX_EXCERPT_CHARS) listOf(paragraph) else splitLong(paragraph) }
    .map { it.trimEnd() }
    .filter { it.isNotBlank() }

/** Junta os trechos escolhidos na ordem do documento e marca onde algo ficou de fora. */
fun joinExcerpts(excerpts: List<String>, selected: Set<Int>): String {
    val chosen = excerpts.indices.filter { it in selected }
    return buildString {
        chosen.forEachIndexed { position, index ->
            if (position > 0) append(if (chosen[position - 1] == index - 1) "\n\n" else "\n\n$GAP\n\n")
            append(excerpts[index])
        }
    }
}

private fun splitLong(paragraph: String): List<String> {
    val out = mutableListOf<String>()
    val current = StringBuilder()
    paragraph.split('\n').forEach { line ->
        line.chunkedByCodePoint(MAX_EXCERPT_CHARS).forEach { piece ->
            if (current.isNotEmpty() && current.length + piece.length > MAX_EXCERPT_CHARS) {
                out += current.toString()
                current.clear()
            }
            if (current.isNotEmpty()) current.append('\n')
            current.append(piece)
        }
    }
    if (current.isNotEmpty()) out += current.toString()
    return out
}

/** Corta sem separar um par substituto (emoji). */
private fun String.chunkedByCodePoint(size: Int): List<String> {
    if (length <= size) return listOf(this)
    val out = mutableListOf<String>()
    var start = 0
    while (start < length) {
        var end = minOf(start + size, length)
        if (end < length && this[end - 1].isHighSurrogate()) end--
        out += substring(start, end)
        start = end
    }
    return out
}
