package io.github.playertwo1.promptlens.core

const val MAX_RULES = 1000
const val MAX_RULE_CHARS = 500
const val MAX_STRUCTURES = 20
const val MAX_SECTIONS = 12
const val SCOPE_CHARS = 200
const val PROJECT_SCOPE = "project:"

/**
 * Regra do usuário. `scope` vazio = global; `project:<chave>` = só naquele projeto; outro valor é o
 * formato legado (nome do workspace).
 */
data class Rule(
    val id: String,
    val text: String,
    val scope: String = "",
    val enabled: Boolean = true,
)

/** Estrutura de prompt: lista ordenada de seções (cabeçalhos). */
data class Structure(
    val id: String,
    val label: String,
    val sections: List<String>,
)

private val BUILT_INS: List<Structure> = listOf(
    Structure(
        "brief", "Task brief",
        listOf(
            "Goal",
            "Background",
            "Requirements",
            "Constraints / out of scope",
            "Edge cases",
            "Acceptance criteria",
            "Assumptions / questions",
        ),
    ),
    Structure("steps", "Steps", listOf("Goal", "Steps", "Verify")),
    Structure(
        "spec", "Feature spec (SDD)",
        listOf(
            "Goal & user value",
            "User scenarios",
            "Functional requirements",
            "Out of scope",
            "Edge cases",
            "Success criteria",
            "Open questions",
        ),
    ),
    Structure(
        "plan", "Technical plan (SDD)",
        listOf(
            "Context & spec reference",
            "Architecture & affected areas",
            "Data & API contracts",
            "Risks & mitigations",
            "Verification plan",
        ),
    ),
)

/** As quatro estruturas embutidas (`brief`, `steps`, `spec`, `plan`). */
fun builtInStructures(): List<Structure> = BUILT_INS

/** Procura primeiro nas embutidas e depois nas personalizadas. */
fun findStructure(id: String, custom: List<Structure>): Structure? =
    BUILT_INS.firstOrNull { it.id == id } ?: custom.firstOrNull { it.id == id }

/** Escopo de um projeto a partir da chave canônica (trunca o caminho para caber em [SCOPE_CHARS]). */
fun projectScope(canonicalPath: String): String =
    PROJECT_SCOPE + canonicalPath.takeChars(SCOPE_CHARS - PROJECT_SCOPE.length)

/** A regra vale neste contexto? (não checa `enabled` nem texto; ver [applicableRules]). */
fun ruleApplies(rule: Rule, workspace: String, project: String?): Boolean {
    if (rule.scope.isEmpty()) return true
    if (rule.scope.startsWith(PROJECT_SCOPE)) {
        return project != null && rule.scope == projectScope(project)
    }
    return rule.scope == workspace
}

/** Textos das regras habilitadas, com texto, que valem neste contexto, na ordem de cadastro. */
fun applicableRules(rules: List<Rule>, workspace: String, project: String?): List<String> =
    rules
        .filter { it.enabled && it.text.rustTrim().isNotEmpty() && ruleApplies(it, workspace, project) }
        .map { it.text.rustTrim() }

/** Limites do fork: texto aparado e cortado, vazias descartadas, no máximo [MAX_RULES]. */
fun sanitizeRules(rules: List<Rule>): List<Rule> =
    rules
        .map { it.copy(text = it.text.rustTrim().takeChars(MAX_RULE_CHARS), scope = it.scope.takeChars(SCOPE_CHARS)) }
        .filter { it.text.isNotEmpty() && it.id.isNotEmpty() }
        .take(MAX_RULES)

/** Limites das estruturas personalizadas: ids únicos, sem conflito com as embutidas. */
fun sanitizeStructures(list: List<Structure>): List<Structure> {
    val seen = BUILT_INS.map { it.id }.toMutableList()
    val out = mutableListOf<Structure>()
    for (s in list) {
        val label = s.label.rustTrim()
        val sections = s.sections.map { it.rustTrim() }.filter { it.isNotEmpty() }.take(MAX_SECTIONS)
        if (s.id.isEmpty() || label.isEmpty() || sections.isEmpty() || s.id in seen) continue
        seen += s.id
        out += Structure(s.id, label, sections)
        if (out.size >= MAX_STRUCTURES) break
    }
    return out
}
