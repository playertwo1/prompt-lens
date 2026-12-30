package io.github.playertwo1.promptlens.skills

import io.github.playertwo1.promptlens.agent.history.str
import io.github.playertwo1.promptlens.agent.history.strOrNull
import io.github.playertwo1.promptlens.core.PROJECT_SCOPE
import io.github.playertwo1.promptlens.core.Rule
import io.github.playertwo1.promptlens.core.ruleApplies
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** Tipo da instrução resolvida (contrato S15, compartilhado com Rust). */
enum class OriginKind(val wire: String) {
    InstrucaoInterna("instrucao_interna"),
    Skill("skill"),
    RegraProjeto("regra_projeto"),
    AlteracaoUsuario("alteracao_usuario"),
    ;

    companion object {
        fun fromWire(value: String): OriginKind? = entries.firstOrNull { it.wire == value }
    }
}

/** Origem da instrução resolvida (contrato S15, compartilhado com Rust). */
enum class OriginSource(val wire: String) {
    Embutida("embutida"),
    Importada("importada"),
    Projeto("projeto"),
    Usuario("usuario"),
    Indisponivel("indisponivel"),
    ;

    companion object {
        fun fromWire(value: String): OriginSource? = entries.firstOrNull { it.wire == value }
    }
}

/** Códigos curtos de motivo de escolha ou descarte, traduzidos na tela. */
object OriginReason {
    const val PADRAO_EMBUTIDO = "padrao_embutido"
    const val ESTRUTURA_SELECIONADA = "estrutura_selecionada"
    const val SKILL_ATIVA = "skill_ativa"
    const val ENXAME_ATIVO = "enxame_ativo"
    const val DIRETIVAS_HARMONIA = "diretivas_harmonia"
    const val VERSAO_FIXADA = "versao_fixada"
    const val REGRA_PROJETO = "regra_projeto"
    const val REGRA_GLOBAL = "regra_global"
    const val ALTERACAO_USUARIO = "alteracao_usuario"
    const val FONTE_INDISPONIVEL = "fonte_indisponivel"
    const val ARQUIVO_REMOVIDO = "arquivo_removido"
    const val VERSAO_ANTERIOR = "versao_anterior"
    const val VERSAO_MAIS_NOVA_IGNORADA = "versao_mais_nova_ignorada"
    const val DESATIVADA = "desativada"
    const val OUTRO_PROJETO = "outro_projeto"
    const val INCOMPATIVEL = "incompativel"
    const val SECAO_CONFLITO = "secao_conflito"
}

/** Alternativa descartada durante a resolução de uma instrução. Nunca guarda caminho absoluto nem corpo. */
data class DiscardedOrigin(
    val id: String,
    val source: OriginSource,
    val reason: String,
) {
    override fun toString(): String = "DiscardedOrigin(id=$id, source=${source.wire}, reason=$reason)"
}

/**
 * Registro de origem de uma instrução montada no envio (S15).
 * Nunca guarda caminho absoluto, credencial ou corpo.
 * Itens com [source] == [OriginSource.Indisponivel] ficam fora dos ativos ([active] == false) e fora do prompt.
 */
data class InstructionOrigin(
    val id: String,
    val kind: OriginKind,
    val source: OriginSource,
    val revision: String,
    val project: String? = null,
    val reason: String,
    val discarded: List<DiscardedOrigin> = emptyList(),
) {
    /** Verdadeiro somente quando a fonte foi confirmada e entrou no envio. */
    val active: Boolean get() = source != OriginSource.Indisponivel

    override fun toString(): String = "InstructionOrigin(id=$id, kind=${kind.wire}, source=${source.wire}, revision=$revision, reason=$reason, discarded=${discarded.size})"
}

/** Projeto ativo passado ao montador do editor (sem expor URI ou caminho absoluto no registro). */
data class OriginProject(
    val id: String,
    val name: String,
    val accessible: Boolean = true,
)

/** Resultado da resolução conjunta de prompt e origens para uma conversa. */
data class ResolvedPrompt(
    val system: String?,
    val origins: List<InstructionOrigin> = emptyList(),
) {
    val activeOrigins: List<InstructionOrigin> get() = origins.filter { it.active }
    val unavailableOrigins: List<InstructionOrigin> get() = origins.filterNot { it.active }
}

/** Resultado interno da resolução de regras (textos ativos + origens). */
data class ResolvedRules(
    val activeTexts: List<String>,
    val origins: List<InstructionOrigin>,
)

private val WINDOWS_DRIVE_PREFIX = Regex("^[A-Za-z]:[\\\\/]")
private val URI_SCHEME_PREFIX = Regex("^[A-Za-z][A-Za-z0-9+.-]*://")
private val CONTROL_CHARS = Regex("[\\r\\n\\t\\u0000-\\u001F]+")

/**
 * Sanitiza um identificador para nunca expor caminho absoluto, URI ou credencial.
 * Extrai apenas o segmento final quando houver separador de caminho.
 */
fun sanitizeOriginId(raw: String, mask: (String) -> String = { it }): String {
    val masked = mask(raw).trim()
    val stripped = stripPathAndScheme(masked)
    val clean = stripped.replace(CONTROL_CHARS, "-").trim().take(80)
    return clean.ifEmpty { "origem" }
}

/**
 * Sanitiza o rótulo de projeto para exibição e JSON: nunca grava caminho absoluto, URI ou credencial.
 */
fun sanitizeProjectLabel(raw: String?, mask: (String) -> String = { it }): String? {
    val input = raw?.trim().orEmpty()
    if (input.isEmpty()) return null
    val masked = mask(input).trim()
    val withoutLocal = masked.removePrefix("local:")
    val stripped = if (looksLikePathOrUri(withoutLocal)) stripPathAndScheme(withoutLocal) else withoutLocal
    val clean = stripped.replace(CONTROL_CHARS, " ").trim().take(60)
    return clean.ifEmpty { null }
}

private fun looksLikePathOrUri(value: String): Boolean = WINDOWS_DRIVE_PREFIX.containsMatchIn(value) ||
    URI_SCHEME_PREFIX.containsMatchIn(value) ||
    value.startsWith("/") ||
    value.startsWith("\\\\") ||
    value.contains('/') ||
    value.contains('\\')

private fun stripPathAndScheme(value: String): String {
    var s = value
    if (URI_SCHEME_PREFIX.containsMatchIn(s)) {
        s = s.substringAfter("://")
    }
    if (WINDOWS_DRIVE_PREFIX.containsMatchIn(s)) {
        s = s.substring(2)
    }
    s = s.trimStart('\\', '/')
    if (s.contains('/') || s.contains('\\')) {
        val segment = s.split('/', '\\').lastOrNull { it.isNotBlank() }.orEmpty()
        s = segment
    }
    val hasAllowedPrefix = s.startsWith("editor:") ||
        s.startsWith("structure:") ||
        s.startsWith("skill:") ||
        s.startsWith("swarm:") ||
        s.startsWith("directives:")
    if (s.contains(':') && !hasAllowedPrefix) {
        val tail = s.substringAfterLast(':')
        if (tail.isNotBlank()) s = tail
    }
    return s
}

/** Codec JSON do registro `origins`, compartilhado com o desktop (Rust). */
object InstructionOriginCodec {
    fun encode(origins: List<InstructionOrigin>): JsonArray = buildJsonArray {
        origins.forEach { add(encodeOne(it)) }
    }

    fun encodeOne(origin: InstructionOrigin): JsonObject = buildJsonObject {
        put("id", origin.id)
        put("kind", origin.kind.wire)
        put("source", origin.source.wire)
        put("revision", origin.revision)
        origin.project?.takeIf { it.isNotBlank() }?.let { put("project", it) }
        put("reason", origin.reason)
        put(
            "discarded",
            buildJsonArray {
                origin.discarded.forEach { d ->
                    add(
                        buildJsonObject {
                            put("id", d.id)
                            put("source", d.source.wire)
                            put("reason", d.reason)
                        },
                    )
                }
            },
        )
    }

    fun decode(array: JsonArray): List<InstructionOrigin> = array.map { decodeOne(it as JsonObject) }

    fun decodeOne(obj: JsonObject): InstructionOrigin {
        val kind = requireNotNull(OriginKind.fromWire(obj.str("kind"))) { "tipo de origem desconhecido" }
        val source = requireNotNull(OriginSource.fromWire(obj.str("source"))) { "fonte de origem desconhecida" }
        val discarded = (obj["discarded"] as? JsonArray).orEmpty().map { item ->
            val d = item as JsonObject
            DiscardedOrigin(
                id = d.str("id"),
                source = requireNotNull(OriginSource.fromWire(d.str("source"))) { "fonte descartada desconhecida" },
                reason = d.str("reason"),
            )
        }
        return InstructionOrigin(
            id = obj.str("id"),
            kind = kind,
            source = source,
            revision = obj.str("revision"),
            project = obj.strOrNull("project")?.takeIf { it.isNotBlank() },
            reason = obj.str("reason"),
            discarded = discarded,
        )
    }
}

/**
 * Montador único de resolução de instruções para editor e conversa.
 * Mantém a precedência atual de [ruleApplies] e [SkillCatalog.resolve], sem criar uma segunda ordem.
 */
object InstructionResolver {

    /**
     * Resolve regras aplicáveis e monta suas origens no mesmo passo.
     * [activeTexts] mantém exatamente a ordem de `applicableRules(rules, workspace = "", project = projectId)`.
     * Arquivos em [unavailableFiles] entram como [OriginSource.Indisponivel], fora de [activeTexts].
     */
    fun resolveRules(
        rules: List<Rule>,
        projectId: String?,
        projectName: String?,
        unavailableFiles: List<String> = emptyList(),
        mask: (String) -> String = { it },
    ): ResolvedRules {
        val safeProject = sanitizeProjectLabel(projectName ?: projectId, mask)
        val activeTexts = mutableListOf<String>()
        val activeOrigins = mutableListOf<InstructionOrigin>()
        val discardedProject = mutableListOf<DiscardedOrigin>()
        val discardedGlobal = mutableListOf<DiscardedOrigin>()

        for (rule in rules) {
            val trimmed = rule.text.trim()
            if (trimmed.isEmpty()) continue
            val isProjectRule = rule.scope.startsWith(PROJECT_SCOPE)
            val applies = ruleApplies(rule, workspace = "", project = projectId)
            val safeId = sanitizeOriginId(rule.id, mask)
            when {
                !rule.enabled -> {
                    if (isProjectRule && applies) {
                        discardedProject += DiscardedOrigin(safeId, OriginSource.Projeto, OriginReason.DESATIVADA)
                    } else if (!isProjectRule && applies) {
                        discardedGlobal += DiscardedOrigin(safeId, OriginSource.Usuario, OriginReason.DESATIVADA)
                    }
                }
                !applies -> {
                    if (isProjectRule) {
                        discardedProject += DiscardedOrigin(safeId, OriginSource.Projeto, OriginReason.OUTRO_PROJETO)
                    }
                }
                else -> {
                    val maskedText = mask(trimmed)
                    activeTexts += maskedText
                    activeOrigins += if (isProjectRule) {
                        InstructionOrigin(
                            id = safeId,
                            kind = OriginKind.RegraProjeto,
                            source = OriginSource.Projeto,
                            revision = skillDigest(maskedText),
                            project = safeProject,
                            reason = OriginReason.REGRA_PROJETO,
                        )
                    } else {
                        InstructionOrigin(
                            id = safeId,
                            kind = OriginKind.AlteracaoUsuario,
                            source = OriginSource.Usuario,
                            revision = skillDigest(maskedText),
                            project = null,
                            reason = OriginReason.REGRA_GLOBAL,
                        )
                    }
                }
            }
        }

        val withDiscarded = attachDiscarded(activeOrigins, discardedProject, discardedGlobal)
        val unavailable = unavailableFiles.distinct().map { fileId ->
            InstructionOrigin(
                id = sanitizeOriginId(fileId, mask),
                kind = OriginKind.RegraProjeto,
                source = OriginSource.Indisponivel,
                revision = "",
                project = safeProject,
                reason = OriginReason.ARQUIVO_REMOVIDO,
            )
        }
        return ResolvedRules(
            activeTexts = activeTexts,
            origins = withDiscarded + unavailable,
        )
    }

    private fun attachDiscarded(
        origins: List<InstructionOrigin>,
        discardedProject: List<DiscardedOrigin>,
        discardedGlobal: List<DiscardedOrigin>,
    ): List<InstructionOrigin> {
        if (discardedProject.isEmpty() && discardedGlobal.isEmpty()) return origins
        var attachedProject = false
        var attachedGlobal = false
        return origins.map { item ->
            when {
                !attachedProject && discardedProject.isNotEmpty() && item.kind == OriginKind.RegraProjeto -> {
                    attachedProject = true
                    item.copy(discarded = item.discarded + discardedProject)
                }
                !attachedGlobal && discardedGlobal.isNotEmpty() && item.kind == OriginKind.AlteracaoUsuario -> {
                    attachedGlobal = true
                    item.copy(discarded = item.discarded + discardedGlobal)
                }
                else -> item
            }
        }
    }

    /**
     * Resolve o prompt de sistema da conversa e o registro `origins` na mesma função.
     * Vinculado diretamente a [SkillCatalog.resolve] (S8) e [resolveRules].
     */
    fun resolveConversation(
        skillRef: SkillRef?,
        skillPinned: Boolean,
        interview: Interview?,
        catalog: SkillCatalog,
        rules: List<Rule> = emptyList(),
        projectId: String? = null,
        projectName: String? = null,
        unavailableFiles: List<String> = emptyList(),
        mask: (String) -> String = { it },
        newMark: () -> String = { "00000000" },
        sectionOverride: SkillSectionOverride? = null,
    ): ResolvedPrompt {
        val safeProject = sanitizeProjectLabel(projectName ?: projectId, mask)
        val origins = mutableListOf<InstructionOrigin>()
        var skillPrompt: String? = null

        if (skillRef != null) {
            when (val resolution = catalog.resolve(skillRef, skillPinned)) {
                is SkillResolution.Matched -> {
                    val skill = resolution.skill
                    val maskedInstructions = if (skill.origin == SkillOrigin.Imported) {
                        mask(skill.instructions)
                    } else {
                        skill.instructions
                    }
                    val sectionResult = SkillSections.apply(
                        baseId = skill.id,
                        baseInstructions = maskedInstructions,
                        projectId = projectId,
                        override = sectionOverride,
                    )
                    val effectiveInstructions = when (sectionResult) {
                        is SectionApplyResult.Applied -> sectionResult.text
                        is SectionApplyResult.Conflict -> sectionResult.baseText
                        is SectionApplyResult.Unchanged -> sectionResult.text
                    }
                    val script = skill.copy(instructions = effectiveInstructions)
                    skillPrompt = SkillProtocol.systemPrompt(script, interview, newMark())
                    val source = if (skill.origin == SkillOrigin.BuiltIn) OriginSource.Embutida else OriginSource.Importada
                    val discarded = buildList {
                        if (resolution.usingPrevious) {
                            catalog.find(skill.id)?.let { newer ->
                                add(
                                    DiscardedOrigin(
                                        id = sanitizeOriginId(newer.id, mask),
                                        source = if (newer.origin == SkillOrigin.BuiltIn) OriginSource.Embutida else OriginSource.Importada,
                                        reason = OriginReason.VERSAO_MAIS_NOVA_IGNORADA,
                                    ),
                                )
                            }
                        } else {
                            catalog.findPrevious(skill.id)?.let { prev ->
                                add(
                                    DiscardedOrigin(
                                        id = sanitizeOriginId(prev.id, mask),
                                        source = if (prev.origin == SkillOrigin.BuiltIn) OriginSource.Embutida else OriginSource.Importada,
                                        reason = OriginReason.VERSAO_ANTERIOR,
                                    ),
                                )
                            }
                        }
                        if (sectionResult is SectionApplyResult.Conflict) {
                            add(
                                DiscardedOrigin(
                                    id = sanitizeOriginId(SkillSections.ORIGIN_ID, mask),
                                    source = OriginSource.Usuario,
                                    reason = OriginReason.SECAO_CONFLITO,
                                ),
                            )
                        }
                    }
                    origins += InstructionOrigin(
                        id = sanitizeOriginId(skill.id, mask),
                        kind = OriginKind.Skill,
                        source = source,
                        revision = skill.digest,
                        project = safeProject,
                        reason = if (resolution.usingPrevious) OriginReason.VERSAO_FIXADA else OriginReason.SKILL_ATIVA,
                        discarded = discarded,
                    )
                    if (sectionResult is SectionApplyResult.Applied) {
                        origins += InstructionOrigin(
                            id = sanitizeOriginId(SkillSections.ORIGIN_ID, mask),
                            kind = OriginKind.AlteracaoUsuario,
                            source = OriginSource.Usuario,
                            revision = sectionResult.replacementDigest,
                            project = safeProject,
                            reason = OriginReason.ALTERACAO_USUARIO,
                        )
                    }
                }
                SkillResolution.Unavailable -> {
                    val incompatible = catalog.find(skillRef.id)?.let { !it.compatible } == true
                    origins += InstructionOrigin(
                        id = sanitizeOriginId(skillRef.id, mask),
                        kind = OriginKind.Skill,
                        source = OriginSource.Indisponivel,
                        revision = "",
                        project = safeProject,
                        reason = if (incompatible) OriginReason.INCOMPATIVEL else OriginReason.FONTE_INDISPONIVEL,
                    )
                }
                is SkillResolution.Changed, is SkillResolution.UnknownVersion -> {
                    origins += InstructionOrigin(
                        id = sanitizeOriginId(skillRef.id, mask),
                        kind = OriginKind.Skill,
                        source = OriginSource.Indisponivel,
                        revision = skillRef.digest.orEmpty(),
                        project = safeProject,
                        reason = OriginReason.FONTE_INDISPONIVEL,
                    )
                }
            }
        }

        val resolvedRules = resolveRules(
            rules = rules,
            projectId = projectId,
            projectName = projectName,
            unavailableFiles = unavailableFiles,
            mask = mask,
        )
        origins += resolvedRules.origins

        val rulesBlock = if (resolvedRules.activeTexts.isEmpty()) {
            null
        } else {
            buildString {
                append("Regras aplicáveis:\n")
                resolvedRules.activeTexts.forEach { append("- ").append(it).append('\n') }
            }.trimEnd()
        }
        val system = listOfNotNull(skillPrompt, rulesBlock).joinToString("\n\n").ifEmpty { null }
        return ResolvedPrompt(system = system, origins = origins)
    }
}
