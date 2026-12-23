package io.github.playertwo1.promptlens.agent

enum class SddIntent {
    Specify,
    Clarify,
    Plan,
    Tasks,
    Implement,
    Analyze,
    Checklist,
    Converge,
    OpenSpecProposal,
    OpenSpecApply,
    Constitution,
}

enum class SddCapability {
    ReadOnly,
    Write,
}

enum class SddArtifact {
    Spec,
    Plan,
    Tasks,
}

data class SddCommandInfo(
    val literal: String,
    val intent: SddIntent,
    val capability: SddCapability,
    val rest: String,
)

private val SDD_LEAD = Regex("^([/$@][A-Za-z][A-Za-z0-9._:-]{0,63})(?:\\s+([\\s\\S]*))?$")

private val SDD_RULES: List<Triple<Regex, SddIntent, SddCapability>> = listOf(
    Triple(Regex("^(?:speckit\\.)?specify$"), SddIntent.Specify, SddCapability.Write),
    Triple(Regex("^openspec\\.(?:proposal|new)$"), SddIntent.OpenSpecProposal, SddCapability.Write),
    Triple(Regex("^(?:speckit\\.)?clarify$"), SddIntent.Clarify, SddCapability.Write),
    Triple(Regex("^(?:speckit\\.)?plan$"), SddIntent.Plan, SddCapability.Write),
    Triple(Regex("^(?:speckit\\.)?tasks$"), SddIntent.Tasks, SddCapability.Write),
    Triple(Regex("^(?:speckit\\.)?implement$"), SddIntent.Implement, SddCapability.Write),
    Triple(Regex("^(?:speckit\\.)?analyze$"), SddIntent.Analyze, SddCapability.ReadOnly),
    Triple(Regex("^(?:speckit\\.)?checklist$"), SddIntent.Checklist, SddCapability.Write),
    Triple(Regex("^(?:speckit\\.)?converge$"), SddIntent.Converge, SddCapability.ReadOnly),
    Triple(Regex("^openspec\\.apply$"), SddIntent.OpenSpecApply, SddCapability.Write),
    Triple(Regex("^(?:speckit\\.)?constitution$"), SddIntent.Constitution, SddCapability.Write),
)

/**
 * Reconhece um comando SDD inicial (`/`, `$` ou `@`), preservando o comando literal.
 * Texto citado, comandos desconhecidos e texto sem prefixo retornam `null` (fluxo comum).
 */
fun recognizeSddCommand(input: String): SddCommandInfo? {
    val trimmed = input.trim()
    val match = SDD_LEAD.matchEntire(trimmed) ?: return null
    val literal = match.groupValues[1]
    val rest = match.groupValues[2]
    val normalized = literal
        .substring(1)
        .map { ch ->
            when (ch) {
                '-', '_', ':' -> '.'
                else -> ch.lowercaseChar()
            }
        }
        .joinToString("")
    val rule = SDD_RULES.firstOrNull { (regex, _, _) -> regex.matches(normalized) } ?: return null
    return SddCommandInfo(
        literal = literal,
        intent = rule.second,
        capability = rule.third,
        rest = rest,
    )
}

fun sddMissingInputs(
    intent: SddIntent,
    contextLabels: List<String>,
    structureId: String? = null,
): List<SddArtifact> {
    fun hasToken(vararg tokens: String): Boolean = contextLabels.any { label ->
        label.lowercase()
            .split(Regex("[^\\p{L}\\p{N}]+"))
            .any { part -> part.removeSuffix("s") in tokens }
    }
    val hasSpec = structureId == "spec" || hasToken("spec", "especificacao", "especificação")
    val hasPlan = structureId == "plan" || hasToken("plan", "plano")
    val hasTasks = hasToken("task", "tarefa")

    val required = when (intent) {
        SddIntent.Specify, SddIntent.OpenSpecProposal, SddIntent.Constitution -> emptyList()
        SddIntent.Clarify, SddIntent.Plan, SddIntent.Checklist, SddIntent.OpenSpecApply -> listOf(SddArtifact.Spec)
        SddIntent.Tasks -> listOf(SddArtifact.Spec, SddArtifact.Plan)
        SddIntent.Implement, SddIntent.Analyze, SddIntent.Converge ->
            listOf(SddArtifact.Spec, SddArtifact.Plan, SddArtifact.Tasks)
    }

    return required.filter { artifact ->
        when (artifact) {
            SddArtifact.Spec -> !hasSpec
            SddArtifact.Plan -> !hasPlan
            SddArtifact.Tasks -> !hasTasks
        }
    }
}
