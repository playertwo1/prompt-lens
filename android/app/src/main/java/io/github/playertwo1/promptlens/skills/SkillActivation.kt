package io.github.playertwo1.promptlens.skills

import java.text.Normalizer

/** Contexto usado antes da seleção para filtrar por escopo, destino, caminhos e forma de uso (C3.2). */
data class SkillActivationContext(
    val target: String? = null,
    val scope: String? = null,
    val activePaths: List<String> = emptyList(),
    val usageForm: SkillUsageForm = SkillUsageForm.ModelSelectable,
)

/** Skill excluída na filtragem ou no ranking, com motivo legível. */
data class ExcludedSkill(
    val id: String,
    val name: String,
    val reason: String,
)

/** Resultado da filtragem pré-seleção (C3.2). */
data class SkillFilterResult(
    val eligible: List<Skill>,
    val excluded: List<ExcludedSkill>,
)

/** Entrada selecionada na lista curta local determinística (C3.3). */
data class SkillShortlistEntry(
    val skill: Skill,
    val score: Int,
    val reasons: List<String>,
)

/** Referência textual selecionada sob demanda dentro do orçamento (C3.5). */
data class SelectedReference(
    val skillId: String,
    val referenceId: String,
    val title: String,
    val content: String,
    val chars: Int,
)

/** Material omitido por orçamento ou por segurança (sem busca externa). */
data class OmittedMaterial(
    val skillId: String,
    val referenceId: String? = null,
    val title: String,
    val reason: String,
    val chars: Int,
)

/** Resultado da lista curta local determinística (C3.3). */
data class SkillShortlistResult(
    val selected: List<SkillShortlistEntry>,
    val excluded: List<ExcludedSkill>,
    val noneRecommended: Boolean,
    val omittedForBudget: List<OmittedMaterial> = emptyList(),
    val contextChars: Int = 0,
) {
    val selectedIds: List<String> get() = selected.map { it.skill.id }
}

/** Conflito explícito detectado em modo Combinado (C3.4). */
data class SkillConflict(
    val firstSkillId: String,
    val secondSkillId: String,
    val explanation: String,
    val resolutionHint: String,
)

/** Análise de responsabilidades, fusão de checagens e conflitos em modo Combinado (C3.4). */
data class SkillConflictReport(
    val primaryOwners: Map<String, String>,
    val mergedChecks: List<String>,
    val conflicts: List<SkillConflict>,
    val explicitUserConstraintPrevails: Boolean = true,
)

/** Compatibilidade de uma skill com um destino conhecido (C3.6). */
enum class TargetCompatibility {
    Compatible,
    Incompatible,
    Unknown,
}

/** Tipo de achado no diagnóstico local do catálogo (C3.6). */
enum class CatalogDiagnosticKind {
    Missing,
    DuplicateId,
    DuplicateName,
    Conflict,
    AmbiguousTrigger,
    Blocked,
    LegacyMetadata,
    TargetIncompatible,
    TargetUnknown,
    ExternalToolReferenceOnly,
}

data class SkillCatalogDiagnostic(
    val kind: CatalogDiagnosticKind,
    val skillIds: List<String>,
    val message: String,
)

data class SkillCatalogDiagnosticReport(
    val target: String?,
    val compatibilityBySkillId: Map<String, TargetCompatibility>,
    val diagnostics: List<SkillCatalogDiagnostic>,
)

/** Utilitários determinísticos de ativação, ranking local, conflitos, referências e diagnóstico (C3.2–C3.6). */
object SkillActivation {
    private val EXTERNAL_URL = Regex("""(?i)\b(https?|file|ftp)://\S+""")
    private val STOP_WORDS = setOf(
        "de", "da", "do", "das", "dos", "e", "o", "a", "os", "as", "um", "uma", "uns", "umas",
        "em", "no", "na", "nos", "nas", "por", "para", "com", "sem", "que", "se", "ao", "aos",
        "me", "meu", "minha", "este", "esta", "esse", "essa", "isso", "isto", "mais", "menos",
        "como", "qual", "quais", "ser", "ter", "foi", "sao", "nao", "sim", "ou", "ja",
        "the", "and", "for", "with", "from", "that", "this", "are", "was", "have", "has",
    )

    fun normalize(text: String): String = Normalizer.normalize(text, Normalizer.Form.NFD)
        .replace(Regex("\\p{Mn}+"), "")
        .lowercase()
        .replace(Regex("[^a-z0-9_./-]+"), " ")
        .trim()

    fun tokens(text: String): Set<String> = normalize(text)
        .split(' ')
        .map { it.trim('.', '-', '_', '/') }
        .filter { it.length >= 3 && it !in STOP_WORDS }
        .toSet()

    /** C3.2: Filtra skills por usabilidade, forma de uso, destino, escopo e padrões de caminho. */
    fun filterForContext(
        skills: List<Skill>,
        context: SkillActivationContext,
    ): SkillFilterResult {
        val eligible = mutableListOf<Skill>()
        val excluded = mutableListOf<ExcludedSkill>()

        for (skill in skills) {
            val reason = exclusionReason(skill, context)
            if (reason == null) {
                eligible += skill
            } else {
                excluded += ExcludedSkill(skill.id, skill.name, reason)
            }
        }
        return SkillFilterResult(eligible, excluded)
    }

    private fun exclusionReason(skill: Skill, context: SkillActivationContext): String? {
        if (!skill.usableForPrompt) {
            return "bloqueada para prompt (ex.: tamanho acima do limite)"
        }
        if (!skill.supportsUsage(context.usageForm)) {
            return when (context.usageForm) {
                SkillUsageForm.UserInvocable -> "não disponível para invocação direta pelo usuário"
                SkillUsageForm.ModelSelectable -> "não elegível para seleção automática pelo modelo"
                SkillUsageForm.AgentPreload -> "não marcada para pré-carga por agente"
            }
        }
        val target = context.target?.trim()?.lowercase()?.takeIf { it.isNotEmpty() }
        if (target != null && skill.supportedTargets.isNotEmpty()) {
            val supported = skill.supportedTargets.map { it.trim().lowercase() }.toSet()
            if (target !in supported) {
                return "destino '$target' não suportado (suportados: ${supported.sorted().joinToString(", ")})"
            }
        }
        val skillScope = skill.scope?.trim()?.lowercase()?.takeIf { it.isNotEmpty() && it != "global" }
        val activeScope = context.scope?.trim()?.lowercase()?.takeIf { it.isNotEmpty() }
        if (skillScope != null && activeScope != skillScope) {
            return "escopo '$skillScope' não corresponde ao escopo ativo '${activeScope ?: "global"}'"
        }
        if (skill.pathPatterns.isNotEmpty()) {
            val matched = context.activePaths.any { path ->
                skill.pathPatterns.any { pattern -> matchPathPattern(pattern, path) }
            }
            if (!matched) {
                return "nenhum caminho ativo corresponde a ${skill.pathPatterns.joinToString(", ")}"
            }
        }
        return null
    }

    /** Correspondência simples de padrões glob (`**`, `*`, `?`) com barras normalizadas. */
    fun matchPathPattern(pattern: String, path: String): Boolean {
        val normPattern = pattern.replace('\\', '/').trimStart('/', '.').trimStart('/')
        val normPath = path.replace('\\', '/').trimStart('/', '.').trimStart('/')
        if (normPattern.isEmpty()) return true
        val regexStr = buildString {
            append("^")
            var i = 0
            while (i < normPattern.length) {
                val c = normPattern[i]
                when {
                    c == '*' && i + 1 < normPattern.length && normPattern[i + 1] == '*' -> {
                        append(".*")
                        i += 2
                        if (i < normPattern.length && normPattern[i] == '/') i++
                        continue
                    }
                    c == '*' -> append("[^/]*")
                    c == '?' -> append("[^/]")
                    c in ".+^$()[]{}|\\" -> {
                        append('\\')
                        append(c)
                    }
                    else -> append(c)
                }
                i++
            }
            append("$")
        }
        return Regex(regexStr, RegexOption.IGNORE_CASE).matches(normPath)
    }
}

/** Ranker local determinístico baseado em resumo + condições de uso + contraexemplos (C3.3). */
object SkillShortlistRanker {
    private const val MIN_SCORE = 3
    private const val DEFAULT_MAX_SELECTED = 3

    fun rank(
        request: String,
        availableSkills: List<Skill>,
        context: SkillActivationContext? = null,
        maxSelected: Int = DEFAULT_MAX_SELECTED,
        summaryBudgetChars: Int = 12_000,
    ): SkillShortlistResult {
        val filterResult = if (context != null) {
            SkillActivation.filterForContext(availableSkills, context)
        } else {
            val (ok, bad) = availableSkills.partition { it.usableForPrompt }
            SkillFilterResult(ok, bad.map { ExcludedSkill(it.id, it.name, "bloqueada para prompt") })
        }

        val normRequest = SkillActivation.normalize(request)
        val reqTokens = SkillActivation.tokens(request)
        val excluded = filterResult.excluded.toMutableList()
        val scored = mutableListOf<SkillShortlistEntry>()

        for (skill in filterResult.eligible) {
            val entry = scoreSkill(skill, normRequest, reqTokens)
            if (entry.score >= MIN_SCORE) {
                scored += entry
            } else {
                val reason = entry.reasons.firstOrNull { it.startsWith("penalidade") }
                    ?: "pontuação abaixo do limiar ($MIN_SCORE)"
                excluded += ExcludedSkill(skill.id, skill.name, reason)
            }
        }

        val ordered = scored.sortedWith(compareByDescending<SkillShortlistEntry> { it.score }.thenBy { it.skill.id })
        val kept = mutableListOf<SkillShortlistEntry>()
        val omitted = mutableListOf<OmittedMaterial>()
        var usedChars = 0

        for (entry in ordered) {
            val lineChars = entry.skill.id.length + entry.skill.name.length + entry.skill.visibleSummary.length + 24
            if (kept.size >= maxSelected) {
                excluded += ExcludedSkill(entry.skill.id, entry.skill.name, "limite da lista curta ($maxSelected)")
            } else if (summaryBudgetChars > 0 && usedChars + lineChars > summaryBudgetChars) {
                omitted += OmittedMaterial(
                    skillId = entry.skill.id,
                    title = entry.skill.name,
                    reason = "budget_exceeded",
                    chars = lineChars,
                )
                excluded += ExcludedSkill(entry.skill.id, entry.skill.name, "omitida por orçamento de contexto")
            } else {
                kept += entry
                usedChars += lineChars
            }
        }

        return SkillShortlistResult(
            selected = kept,
            excluded = excluded,
            noneRecommended = kept.isEmpty(),
            omittedForBudget = omitted,
            contextChars = usedChars,
        )
    }

    private fun scoreSkill(skill: Skill, normRequest: String, reqTokens: Set<String>): SkillShortlistEntry {
        var score = 0
        val reasons = mutableListOf<String>()

        val normId = SkillActivation.normalize(skill.id)
        val normName = SkillActivation.normalize(skill.name)
        if (normId.isNotEmpty() && normRequest.contains(normId)) {
            score += 8
            reasons += "menção explícita ao id '${skill.id}'"
        } else if (normName.isNotEmpty() && normRequest.contains(normName)) {
            score += 6
            reasons += "menção explícita ao nome '${skill.name}'"
        }

        val whenHits = skill.whenToUse.count { cond -> matchesCondition(cond, normRequest, reqTokens) }
        if (whenHits > 0) {
            score += whenHits * 3
            reasons += "condições de uso compatíveis ($whenHits)"
        }

        val negHits = skill.whenNotToUse.count { cond -> matchesCondition(cond, normRequest, reqTokens) }
        if (negHits > 0) {
            score -= negHits * 5
            reasons += "penalidade por contraexemplo ($negHits)"
        }

        val summaryOverlap = SkillActivation.tokens(skill.visibleSummary).intersect(reqTokens)
        if (summaryOverlap.isNotEmpty()) {
            score += summaryOverlap.size.coerceAtMost(3)
            reasons += "resumo alinhado (${summaryOverlap.take(3).joinToString(", ")})"
        }

        val outputOverlap = skill.outputs.flatMap { SkillActivation.tokens(it) }.toSet().intersect(reqTokens)
        if (outputOverlap.isNotEmpty()) {
            score += outputOverlap.size.coerceAtMost(2)
            reasons += "entrega solicitada (${outputOverlap.take(2).joinToString(", ")})"
        }

        return SkillShortlistEntry(skill, score, reasons)
    }

    private fun matchesCondition(condition: String, normRequest: String, reqTokens: Set<String>): Boolean {
        val normCond = SkillActivation.normalize(condition)
        if (normCond.length >= 6 && normRequest.contains(normCond)) return true
        val condTokens = SkillActivation.tokens(condition)
        if (condTokens.isEmpty()) return false
        val overlap = condTokens.intersect(reqTokens).size
        return when (condTokens.size) {
            1 -> overlap == 1
            2 -> overlap >= 2
            else -> overlap >= 2
        }
    }
}

/** Analisa modo Combinado: 1 responsável por entrega, checagens fundidas e conflitos (C3.4). */
object SkillConflictAnalyzer {
    private val CHECK_GROUPS = listOf(
        "Citar trecho literal do pedido original" to listOf("literal", "quote", "trecho"),
        "Preservar intenção e restrições explícitas do usuário" to listOf("restric", "intencao", "original"),
        "Listar pontos em aberto sem inventar fatos" to listOf("aberto", "lacuna", "nao invent", "não invent"),
        "Não conceder permissões nem executar scripts/comandos" to listOf("permiss", "comando", "script", "execut"),
    )

    fun analyze(skills: List<Skill>, request: String = ""): SkillConflictReport {
        val primaryOwners = LinkedHashMap<String, String>()
        val conflicts = mutableListOf<SkillConflict>()
        val seenPairs = mutableSetOf<Pair<String, String>>()

        for (skill in skills) {
            val deliverables = skill.outputs.ifEmpty { listOf(skill.capability.name) }
            for (raw in deliverables) {
                val key = raw.trim().lowercase()
                if (key.isNotEmpty() && key !in primaryOwners) {
                    primaryOwners[key] = skill.id
                }
            }
        }

        for (i in skills.indices) {
            for (j in i + 1 until skills.size) {
                val a = skills[i]
                val b = skills[j]
                val pair = listOf(a.id, b.id).sorted().let { it[0] to it[1] }
                if (pair in seenPairs) continue
                val explicitConflict = b.id in a.conflictsWith || a.id in b.conflictsWith
                if (explicitConflict) {
                    seenPairs += pair
                    conflicts += SkillConflict(
                        firstSkillId = a.id,
                        secondSkillId = b.id,
                        explanation = "As skills '${a.id}' e '${b.id}' têm objetivos ou modos de entrega sobrepostos/conflitantes.",
                        resolutionHint = if (request.isNotBlank()) {
                            "Mantenha a restrição explícita do pedido e escolha qual entrega tem prioridade."
                        } else {
                            "Escolha qual skill lidera a entrega principal e use a outra apenas como etapa separada."
                        },
                    )
                }
            }
        }

        val mergedChecks = CHECK_GROUPS.mapNotNull { (label, hints) ->
            val count = skills.count { skill ->
                val text = (skill.instructions + " " + skill.whenNotToUse.joinToString(" ")).lowercase()
                hints.any { it in text }
            }
            if (count >= 2) label else null
        }

        return SkillConflictReport(
            primaryOwners = primaryOwners,
            mergedChecks = mergedChecks,
            conflicts = conflicts,
            explicitUserConstraintPrevails = true,
        )
    }
}

/** Seleção de referências/exemplos textuais sob demanda dentro de orçamento conjunto (C3.5). */
object SkillReferenceSelector {
    private val EXTERNAL_URL = Regex("""(?i)\b(https?|file|ftp)://\S+""")

    fun select(
        skills: List<Skill>,
        request: String,
        budgetChars: Int,
    ): Pair<List<SelectedReference>, List<OmittedMaterial>> {
        if (budgetChars <= 0) {
            val allOmitted = skills.flatMap { skill ->
                skill.references.map { ref ->
                    OmittedMaterial(skill.id, ref.id, ref.title, "budget_exceeded", ref.content.length)
                }
            }
            return emptyList<SelectedReference>() to allOmitted
        }

        val reqTokens = SkillActivation.tokens(request)
        val normRequest = SkillActivation.normalize(request)

        data class Candidate(val skillId: String, val ref: SkillReference, val score: Int)

        val candidates = skills.flatMap { skill ->
            skill.references.map { ref ->
                val score = scoreReference(ref, normRequest, reqTokens)
                Candidate(skill.id, ref, score)
            }
        }.filter { it.score > 0 }
            .sortedWith(compareByDescending<Candidate> { it.score }.thenBy { it.skillId }.thenBy { it.ref.id })

        val selected = mutableListOf<SelectedReference>()
        val omitted = mutableListOf<OmittedMaterial>()
        var remaining = budgetChars

        for (candidate in candidates) {
            val safeContent = EXTERNAL_URL.replace(candidate.ref.content, "[link-externo-nao-buscado]")
            val length = safeContent.length
            if (length <= remaining) {
                selected += SelectedReference(
                    skillId = candidate.skillId,
                    referenceId = candidate.ref.id,
                    title = candidate.ref.title,
                    content = safeContent,
                    chars = length,
                )
                remaining -= length
            } else {
                omitted += OmittedMaterial(
                    skillId = candidate.skillId,
                    referenceId = candidate.ref.id,
                    title = candidate.ref.title,
                    reason = "budget_exceeded",
                    chars = length,
                )
            }
        }
        return selected to omitted
    }

    private fun scoreReference(ref: SkillReference, normRequest: String, reqTokens: Set<String>): Int {
        var score = 0
        val normTitle = SkillActivation.normalize(ref.title)
        if (normTitle.length >= 4 && normRequest.contains(normTitle)) score += 4
        val kwTokens = ref.keywords.flatMap { SkillActivation.tokens(it) }.toSet()
        score += kwTokens.intersect(reqTokens).size * 2
        val titleTokens = SkillActivation.tokens(ref.title)
        score += titleTokens.intersect(reqTokens).size
        return score
    }
}

/** Diagnóstico local de catálogo: ausentes, duplicadas, conflitos e compatibilidade de destino (C3.6). */
object SkillCatalogDiagnostics {
    fun inspect(
        skills: List<Skill>,
        requestedIds: List<String> = emptyList(),
        target: String? = null,
    ): SkillCatalogDiagnosticReport {
        val diagnostics = mutableListOf<SkillCatalogDiagnostic>()
        val byId = skills.groupBy { it.id }
        val presentIds = byId.keys

        collectDuplicateDiagnostics(skills, byId, diagnostics)
        collectMissingDiagnostics(requestedIds, presentIds, diagnostics)
        collectSkillMetadataDiagnostics(skills, presentIds, diagnostics)

        val normTarget = target?.trim()?.lowercase()?.takeIf { it.isNotEmpty() }
        val compat = evaluateTargetCompatibility(skills, normTarget, diagnostics)

        return SkillCatalogDiagnosticReport(
            target = normTarget,
            compatibilityBySkillId = compat,
            diagnostics = diagnostics,
        )
    }

    private fun collectDuplicateDiagnostics(
        skills: List<Skill>,
        byId: Map<String, List<Skill>>,
        out: MutableList<SkillCatalogDiagnostic>,
    ) {
        byId.filterValues { it.size > 1 }.forEach { (id, group) ->
            out += SkillCatalogDiagnostic(
                kind = CatalogDiagnosticKind.DuplicateId,
                skillIds = List(group.size) { id },
                message = "ID duplicado '$id' encontrado ${group.size} vezes no catálogo.",
            )
        }
        skills.groupBy { SkillActivation.normalize(it.name) }
            .filter { (k, v) -> k.isNotEmpty() && v.map { it.id }.distinct().size > 1 }
            .forEach { (name, group) ->
                val ids = group.map { it.id }.distinct()
                out += SkillCatalogDiagnostic(
                    kind = CatalogDiagnosticKind.DuplicateName,
                    skillIds = ids,
                    message = "Nome normalizado ambíguo '$name' compartilhado por: ${ids.joinToString(", ")}.",
                )
            }
    }

    private fun collectMissingDiagnostics(
        requestedIds: List<String>,
        presentIds: Set<String>,
        out: MutableList<SkillCatalogDiagnostic>,
    ) {
        requestedIds.distinct().filter { it !in presentIds }.forEach { missingId ->
            out += SkillCatalogDiagnostic(
                kind = CatalogDiagnosticKind.Missing,
                skillIds = listOf(missingId),
                message = "Skill solicitada '$missingId' está ausente no catálogo local.",
            )
        }
    }

    private fun collectSkillMetadataDiagnostics(
        skills: List<Skill>,
        presentIds: Set<String>,
        out: MutableList<SkillCatalogDiagnostic>,
    ) {
        val seenConflicts = mutableSetOf<Pair<String, String>>()
        for (skill in skills) {
            if (skill.blocks.isNotEmpty()) {
                out += buildBlockedDiagnostic(skill)
            }
            if (skill.whenToUse.isEmpty() && skill.whenNotToUse.isEmpty()) {
                out += SkillCatalogDiagnostic(
                    kind = CatalogDiagnosticKind.LegacyMetadata,
                    skillIds = listOf(skill.id),
                    message = "Skill '${skill.id}' está no formato legado (sem whenToUse/whenNotToUse); continua utilizável.",
                )
            }
            collectDeclaredConflicts(skill, presentIds, seenConflicts, out)
        }
    }

    private fun buildBlockedDiagnostic(skill: Skill): SkillCatalogDiagnostic = if (skill.referencesExternalToolsOrScripts) {
        SkillCatalogDiagnostic(
            kind = CatalogDiagnosticKind.ExternalToolReferenceOnly,
            skillIds = listOf(skill.id),
            message = "Skill '${skill.id}' cita ferramentas/scripts apenas como referência textual; nenhuma permissão é concedida.",
        )
    } else {
        SkillCatalogDiagnostic(
            kind = CatalogDiagnosticKind.Blocked,
            skillIds = listOf(skill.id),
            message = "Skill '${skill.id}' possui bloqueio: ${skill.blocks.joinToString(", ")}.",
        )
    }

    private fun collectDeclaredConflicts(
        skill: Skill,
        presentIds: Set<String>,
        seenConflicts: MutableSet<Pair<String, String>>,
        out: MutableList<SkillCatalogDiagnostic>,
    ) {
        for (otherId in skill.conflictsWith) {
            if (otherId in presentIds) {
                val pair = listOf(skill.id, otherId).sorted().let { it[0] to it[1] }
                if (seenConflicts.add(pair)) {
                    out += SkillCatalogDiagnostic(
                        kind = CatalogDiagnosticKind.Conflict,
                        skillIds = listOf(pair.first, pair.second),
                        message = "Conflito declarado entre '${pair.first}' e '${pair.second}'.",
                    )
                }
            }
        }
    }

    private fun evaluateTargetCompatibility(
        skills: List<Skill>,
        normTarget: String?,
        out: MutableList<SkillCatalogDiagnostic>,
    ): Map<String, TargetCompatibility> {
        val compat = LinkedHashMap<String, TargetCompatibility>()
        for (skill in skills.distinctBy { it.id }) {
            val status = resolveTargetStatus(skill, normTarget)
            compat[skill.id] = status
            if (status == TargetCompatibility.Incompatible) {
                out += SkillCatalogDiagnostic(
                    kind = CatalogDiagnosticKind.TargetIncompatible,
                    skillIds = listOf(skill.id),
                    message = "Skill '${skill.id}' não declara suporte ao destino '$normTarget'.",
                )
            } else if (normTarget != null && status == TargetCompatibility.Unknown && skill.referencesExternalToolsOrScripts) {
                out += SkillCatalogDiagnostic(
                    kind = CatalogDiagnosticKind.TargetUnknown,
                    skillIds = listOf(skill.id),
                    message = "Compatibilidade de '${skill.id}' com '$normTarget' é desconhecida (cita ferramentas/scripts externos).",
                )
            }
        }
        return compat
    }

    private fun resolveTargetStatus(skill: Skill, normTarget: String?): TargetCompatibility = when {
        normTarget == null -> TargetCompatibility.Unknown
        skill.supportedTargets.isEmpty() ->
            if (skill.referencesExternalToolsOrScripts) TargetCompatibility.Unknown else TargetCompatibility.Compatible
        normTarget in skill.supportedTargets.map { it.trim().lowercase() } -> TargetCompatibility.Compatible
        else -> TargetCompatibility.Incompatible
    }
}
