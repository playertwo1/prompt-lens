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

private fun splitLines(text: String): List<String> = if (text.isEmpty()) emptyList() else text.replace("\r\n", "\n").split('\n')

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
    if (a.isEmpty()) return b.map { DiffLine(DiffLineKind.ADDED, it) }
    if (b.isEmpty()) return a.map { DiffLine(DiffLineKind.REMOVED, it) }

    var prefix = 0
    val minSize = minOf(a.size, b.size)
    while (prefix < minSize && a[prefix] == b[prefix]) {
        prefix++
    }
    var suffix = 0
    while (suffix < minSize - prefix && a[a.size - 1 - suffix] == b[b.size - 1 - suffix]) {
        suffix++
    }

    val midA = a.subList(prefix, a.size - suffix)
    val midB = b.subList(prefix, b.size - suffix)
    val m = midA.size
    val n = midB.size

    val result = ArrayList<DiffLine>(a.size + b.size)
    for (k in 0 until prefix) {
        result += DiffLine(DiffLineKind.UNCHANGED, a[k])
    }

    if (m == 0) {
        for (line in midB) result += DiffLine(DiffLineKind.ADDED, line)
    } else if (n == 0) {
        for (line in midA) result += DiffLine(DiffLineKind.REMOVED, line)
    } else if (m.toLong() * n.toLong() > MAX_LCS_CELLS) {
        for (line in midA) result += DiffLine(DiffLineKind.REMOVED, line)
        for (line in midB) result += DiffLine(DiffLineKind.ADDED, line)
    } else {
        diffMiddleLcs(midA, midB, result)
    }

    for (k in a.size - suffix until a.size) {
        result += DiffLine(DiffLineKind.UNCHANGED, a[k])
    }
    return result
}

private fun diffMiddleLcs(midA: List<String>, midB: List<String>, out: MutableList<DiffLine>) {
    val m = midA.size
    val n = midB.size
    val stride = n + 1
    val lcs = IntArray((m + 1) * stride)
    for (i in m - 1 downTo 0) {
        for (j in n - 1 downTo 0) {
            lcs[i * stride + j] = if (midA[i] == midB[j]) {
                1 + lcs[(i + 1) * stride + (j + 1)]
            } else {
                maxOf(lcs[(i + 1) * stride + j], lcs[i * stride + (j + 1)])
            }
        }
    }
    var i = 0
    var j = 0
    while (i < m || j < n) {
        when {
            i < m && j < n && midA[i] == midB[j] -> {
                out += DiffLine(DiffLineKind.UNCHANGED, midA[i])
                i++
                j++
            }
            j == n || (i < m && lcs[(i + 1) * stride + j] >= lcs[i * stride + (j + 1)]) -> {
                out += DiffLine(DiffLineKind.REMOVED, midA[i])
                i++
            }
            else -> {
                out += DiffLine(DiffLineKind.ADDED, midB[j])
                j++
            }
        }
    }
}
