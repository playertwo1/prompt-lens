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
    val assessment: String = "Avaliação da ideia",
    val facts: String = "Fatos com fonte citada pela IA (confira)",
    val assumptions: String = "Suposições",
    val gaps: String = "Lacunas",
    val experiment: String = "Experimento sugerido",
    val abandon: String = "Critério de abandono",
    val verdict: String = "Veredito",
    val pendingFindings: String = "Pendências de qualidade",
    val bugInvestigation: String = "Investigação de bug",
    val regressionProven: String = "Regressão comprovada",
    val regressionMissing: String = "Sem prova de regressão",
    val bugVersion: String = "Versão",
    val bugEnvironment: String = "Ambiente",
    val bugSteps: String = "Passos mínimos",
    val bugExpected: String = "Esperado",
    val bugObserved: String = "Observado",
    val bugFrequency: String = "Frequência",
    val bugEvidence: String = "Evidências",
    val bugHypothesis: String = "Hipótese",
    val bugRival: String = "Hipótese rival",
    val bugCollect: String = "Coleta necessária",
    val verdictNames: Map<AssessmentVerdict, String> = emptyMap(),
    val findingKinds: Map<FindingKind, String> = emptyMap(),
)

/** Decisões em Markdown, com motivo, alternativas descartadas e tudo o que segue em aberto. */
fun Interview.toMarkdown(labels: InterviewExportLabels): String = buildString {
    append("# ").append(labels.title).append("\n\n## ").append(labels.goal).append("\n\n").append(goal).append('\n')
    assessment?.normalized()?.takeIf { !it.isEmpty() }?.let { a ->
        append("\n## ").append(labels.assessment).append('\n')
        a.verdict?.let { v ->
            append("\n- ").append(labels.verdict).append(": ").append(labels.verdictNames[v] ?: v.wire)
            a.reason?.let { r -> append(" — ").append(r) }
            append('\n')
        }
        if (a.facts.isNotEmpty()) {
            append("\n### ").append(labels.facts).append("\n\n")
            a.facts.forEach { f -> append("- ").append(f.text).append(" (").append(f.source).append(")\n") }
        }
        if (a.assumptions.isNotEmpty()) {
            append("\n### ").append(labels.assumptions).append("\n\n")
            a.assumptions.forEach { append("- ").append(it).append('\n') }
        }
        if (a.gaps.isNotEmpty()) {
            append("\n### ").append(labels.gaps).append("\n\n")
            a.gaps.forEach { append("- ").append(it).append('\n') }
        }
        a.experiment?.let { e ->
            append("\n### ").append(labels.experiment).append("\n\n")
            if (e.action.isNotEmpty()) append("- ").append(e.action).append('\n')
            if (e.abandon.isNotEmpty()) append("- ").append(labels.abandon).append(": ").append(e.abandon).append('\n')
        }
    }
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
    if (pendingFindings.isNotEmpty()) {
        append("\n## ").append(labels.pendingFindings).append("\n\n")
        pendingFindings.forEach { f ->
            append("- [").append(labels.findingKinds[f.kind] ?: f.kind.wire).append("] ").append(f.why)
            if (f.question.isNotEmpty()) append(" — ").append(f.question)
            append('\n')
        }
    }
    bug?.normalized()?.takeIf { !it.isEmpty() }?.let { b ->
        append("\n## ").append(labels.bugInvestigation).append("\n\n")
        b.version?.let { append("- ").append(labels.bugVersion).append(": ").append(it).append('\n') }
        b.environment?.let { append("- ").append(labels.bugEnvironment).append(": ").append(it).append('\n') }
        b.steps?.let { append("- ").append(labels.bugSteps).append(": ").append(it).append('\n') }
        b.expected?.let { append("- ").append(labels.bugExpected).append(": ").append(it).append('\n') }
        b.observed?.let { append("- ").append(labels.bugObserved).append(": ").append(it).append('\n') }
        b.frequency?.let { append("- ").append(labels.bugFrequency).append(": ").append(it).append('\n') }
        b.diagnosis?.let { d ->
            if (d.evidence.isNotEmpty()) append("- ").append(labels.bugEvidence).append(": ").append(d.evidence.joinToString("; ")).append('\n')
            d.hypothesis?.let { append("- ").append(labels.bugHypothesis).append(": ").append(it).append('\n') }
            d.rival?.let { append("- ").append(labels.bugRival).append(": ").append(it).append('\n') }
            if (d.collect.isNotEmpty()) append("- ").append(labels.bugCollect).append(": ").append(d.collect.joinToString("; ")).append('\n')
        }
        append("- ").append(if (b.regressionProven) labels.regressionProven else labels.regressionMissing).append('\n')
    }
}

/** Exporta o prompt revisado levando explicitamente todas as pendências de qualidade (S13). */
fun Interview.exportPromptWithPendingFindings(heading: String): String = SkillProtocol.withOpenItems(goal, this, heading)

/**
 * Prompt de correção limitado ao caso e à regressão (S14).
 * Retorna nulo enquanto o diagnóstico não tiver reprodução e aprovação explícita da pessoa.
 */
fun Interview.bugFixPrompt(): String? {
    val b = bug?.normalized() ?: return null
    if (!b.approved || !b.hasReproduction) return null
    return buildString {
        append("# Correção limitada ao caso\n\n")
        append("## Relato\n")
        b.version?.let { append("- Versão: ").append(it).append('\n') }
        b.environment?.let { append("- Ambiente: ").append(it).append('\n') }
        append("- Passos mínimos: ").append(b.steps).append('\n')
        b.expected?.let { append("- Esperado: ").append(it).append('\n') }
        append("- Observado: ").append(b.observed).append('\n')
        b.frequency?.let { append("- Frequência: ").append(it).append('\n') }
        b.diagnosis?.let { d ->
            append("\n## Diagnóstico aprovado\n")
            if (d.evidence.isNotEmpty()) append("- Evidências: ").append(d.evidence.joinToString("; ")).append('\n')
            d.hypothesis?.let { append("- Hipótese principal: ").append(it).append('\n') }
            d.rival?.let { append("- Hipótese rival: ").append(it).append('\n') }
            append("- Certeza da causa: ").append(if (d.certain) "confirmada" else "incerta").append('\n')
        }
        append("\n## Regressão\n")
        append(
            if (b.regressionProven) {
                "- Prova de regressão confirmada na configuração ${b.before!!.config} (antes: ${b.before.result}, depois: ${b.after!!.result}).\n"
            } else {
                "- Sem prova de regressão completa (exige antes e depois na mesma configuração, falhou antes e passou depois).\n"
            },
        )
        append("- Restrição: limitar a correção a este caso e ao teste de regressão, sem publicar issue ou PR.\n")
    }.trim()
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
    for (i in a.indices.reversed()) {
        for (j in b.indices.reversed()) {
            common[i][j] = if (a[i] == b[j]) common[i + 1][j + 1] + 1 else maxOf(common[i + 1][j], common[i][j + 1])
        }
    }
    val out = ArrayList<DiffLine>(a.size + b.size)
    var i = 0
    var j = 0
    while (i < a.size || j < b.size) {
        when {
            i < a.size && j < b.size && a[i] == b[j] -> {
                out += DiffLine(DiffKind.Same, a[i])
                i++
                j++
            }
            j >= b.size || (i < a.size && common[i + 1][j] >= common[i][j + 1]) -> out += DiffLine(DiffKind.Removed, a[i++])
            else -> out += DiffLine(DiffKind.Added, b[j++])
        }
    }
    return out
}

private const val MAX_DIFF_CELLS = 1_000_000L
