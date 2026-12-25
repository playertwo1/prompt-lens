package io.github.playertwo1.promptlens.core

enum class DiffLineKind {
    UNCHANGED,
    REMOVED,
    ADDED,
}

data class DiffLine(
    val kind: DiffLineKind,
    val text: String,
)

private const val MAX_LCS_CELLS = 200_000

private fun splitLines(text: String): List<String> =
    if (text.isEmpty()) emptyList() else text.replace("\r\n", "\n").split('\n')

/**
 * Calcula diferenças linha a linha entre [before] e [after] usando LCS puro em Kotlin, com teto
 * de memória para textos muito longos.
 */
fun diffLines(before: String, after: String): List<DiffLine> {
    if (before == after) {
        return splitLines(before).map { DiffLine(DiffLineKind.UNCHANGED, it) }
    }
    val a = splitLines(before)
    val b = splitLines(after)
    val m = a.size
    val n = b.size
    if (m == 0) return b.map { DiffLine(DiffLineKind.ADDED, it) }
    if (n == 0) return a.map { DiffLine(DiffLineKind.REMOVED, it) }

    if (m.toLong() * n.toLong() > MAX_LCS_CELLS) {
        return a.map { DiffLine(DiffLineKind.REMOVED, it) } +
            b.map { DiffLine(DiffLineKind.ADDED, it) }
    }

    val stride = n + 1
    val lcs = IntArray((m + 1) * stride)
    for (i in m - 1 downTo 0) {
        for (j in n - 1 downTo 0) {
            lcs[i * stride + j] = if (a[i] == b[j]) {
                1 + lcs[(i + 1) * stride + (j + 1)]
            } else {
                maxOf(lcs[(i + 1) * stride + j], lcs[i * stride + (j + 1)])
            }
        }
    }

    val result = ArrayList<DiffLine>(m + n)
    var i = 0
    var j = 0
    while (i < m || j < n) {
        when {
            i < m && j < n && a[i] == b[j] -> {
                result += DiffLine(DiffLineKind.UNCHANGED, a[i])
                i++
                j++
            }
            j == n || (i < m && lcs[(i + 1) * stride + j] >= lcs[i * stride + (j + 1)]) -> {
                result += DiffLine(DiffLineKind.REMOVED, a[i])
                i++
            }
            else -> {
                result += DiffLine(DiffLineKind.ADDED, b[j])
                j++
            }
        }
    }
    return result
}
