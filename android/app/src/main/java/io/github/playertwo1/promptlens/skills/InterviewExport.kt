package io.github.playertwo1.promptlens.skills

/** Títulos já traduzidos do documento de decisões. */
data class InterviewExportLabels(
    val title: String,
    val goal: String,
    val decided: String,
    val open: String,
    val reason: String,
    val discarded: String,
    val review: String,
)

/** Decisões em Markdown, com motivo, alternativas descartadas e tudo o que segue em aberto. */
fun Interview.toMarkdown(labels: InterviewExportLabels): String = buildString {
    append("# ").append(labels.title).append("\n\n## ").append(labels.goal).append("\n\n").append(goal).append('\n')
    if (decided.isNotEmpty()) {
        append("\n## ").append(labels.decided).append('\n')
        decided.forEach { d ->
            append("\n### ").append(d.question).append("\n\n").append(d.answer).append('\n')
            d.reason?.let { append("\n- ").append(labels.reason).append(": ").append(it).append('\n') }
            if (d.discarded.isNotEmpty()) {
                append(if (d.reason == null) "\n- " else "- ").append(labels.discarded).append(": ")
                    .append(d.discarded.joinToString("; ") { it.title }).append('\n')
            }
        }
    }
    if (open.isNotEmpty()) {
        append("\n## ").append(labels.open).append("\n\n")
        open.forEach { d ->
            append("- ").append(d.question)
            if (d.status == DecisionStatus.Review) append(" (").append(labels.review).append(": ").append(d.answer).append(')')
            append('\n')
        }
    }
}

enum class DiffKind { Same, Removed, Added }

data class DiffLine(val kind: DiffKind, val text: String)

/** Diferença por linha entre o original e a proposta. Textos muito longos caem em remoção e inclusão inteiras. */
fun lineDiff(before: String, after: String): List<DiffLine> {
    val a = before.trim().lines()
    val b = after.trim().lines()
    if (a.size.toLong() * b.size > MAX_DIFF_CELLS) {
        return a.map { DiffLine(DiffKind.Removed, it) } + b.map { DiffLine(DiffKind.Added, it) }
    }
    val common = Array(a.size + 1) { IntArray(b.size + 1) }
    for (i in a.indices.reversed()) for (j in b.indices.reversed()) {
        common[i][j] = if (a[i] == b[j]) common[i + 1][j + 1] + 1 else maxOf(common[i + 1][j], common[i][j + 1])
    }
    val out = ArrayList<DiffLine>(a.size + b.size)
    var i = 0
    var j = 0
    while (i < a.size || j < b.size) {
        when {
            i < a.size && j < b.size && a[i] == b[j] -> { out += DiffLine(DiffKind.Same, a[i]); i++; j++ }
            j >= b.size || (i < a.size && common[i + 1][j] >= common[i][j + 1]) -> out += DiffLine(DiffKind.Removed, a[i++])
            else -> out += DiffLine(DiffKind.Added, b[j++])
        }
    }
    return out
}

private const val MAX_DIFF_CELLS = 1_000_000L
