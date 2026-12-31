package io.github.playertwo1.promptlens.editor

import io.github.playertwo1.promptlens.core.ContextBlock
import io.github.playertwo1.promptlens.core.ContextLevel
import io.github.playertwo1.promptlens.core.EnhanceParams
import io.github.playertwo1.promptlens.core.Item
import io.github.playertwo1.promptlens.core.OptimizationTarget
import io.github.playertwo1.promptlens.core.RedactionReport
import io.github.playertwo1.promptlens.core.Rule
import io.github.playertwo1.promptlens.core.Structure
import io.github.playertwo1.promptlens.core.Style
import io.github.playertwo1.promptlens.core.SystemPromptInput
import io.github.playertwo1.promptlens.core.TokenEncoding
import io.github.playertwo1.promptlens.core.TokenTreeNode
import io.github.playertwo1.promptlens.core.Variables
import io.github.playertwo1.promptlens.core.buildEnhanceInput
import io.github.playertwo1.promptlens.core.buildSystemPrompt
import io.github.playertwo1.promptlens.core.buildTokenTree
import io.github.playertwo1.promptlens.core.buildUserMessageWithRefinement
import io.github.playertwo1.promptlens.core.countTokens
import io.github.playertwo1.promptlens.core.expand
import io.github.playertwo1.promptlens.core.findStructure
import io.github.playertwo1.promptlens.core.fitBudgetWithReport
import io.github.playertwo1.promptlens.core.itemOf
import io.github.playertwo1.promptlens.core.redactAttachmentDetailed
import io.github.playertwo1.promptlens.core.redactSecretsDetailed
import io.github.playertwo1.promptlens.skills.BuiltInSkills
import io.github.playertwo1.promptlens.skills.InstructionOrigin
import io.github.playertwo1.promptlens.skills.InstructionResolver
import io.github.playertwo1.promptlens.skills.OriginKind
import io.github.playertwo1.promptlens.skills.OriginProject
import io.github.playertwo1.promptlens.skills.OriginReason
import io.github.playertwo1.promptlens.skills.OriginSource
import io.github.playertwo1.promptlens.skills.Skill
import io.github.playertwo1.promptlens.skills.SkillDynamicPromptBuilder
import io.github.playertwo1.promptlens.skills.SkillSelectionMode
import io.github.playertwo1.promptlens.skills.sanitizeProjectLabel
import io.github.playertwo1.promptlens.skills.skillDigest
import io.github.playertwo1.promptlens.swarm.RoleContract
import io.github.playertwo1.promptlens.swarm.SwarmDynamicPromptBuilder
import io.github.playertwo1.promptlens.swarm.SwarmSelectionMode
import java.time.LocalDateTime

/** Fonte do envio: o rascunho (attachmentId = null) ou um anexo incluído. */
data class PayloadSource(
    val attachmentId: String?,
    val name: String,
    val chars: Int,
    val estimatedTokens: Int,
    /** O orçamento cortou o conteúdo deste anexo. */
    val truncated: Boolean,
    val maskedSecrets: Int,
)

/**
 * Envio pronto e já sanitizado. Só este objeto chega ao motor de melhoria. [sources] lista exatamente o
 * que entra em [user]. [omittedSources] são anexos fora do orçamento (ou em nível Off), que não são
 * enviados. [bypass] é o texto devolvido sem chamar o modelo (um comando sozinho, sem anexos).
 */
data class PreparedPayload(
    val draftId: String,
    val revision: Long,
    val system: String,
    val user: String,
    val activeCommand: String?,
    val bypass: String?,
    /** Pedido mascarado (sem o comando inicial). */
    val request: String,
    val level: ContextLevel,
    val sources: List<PayloadSource>,
    val omittedSources: List<String>,
    val maskedSecrets: Int,
    val usedChars: Int,
    val usedTokens: Int = 0,
    val budgetTokens: Int = level.budget,
    val tokenEncoding: TokenEncoding = TokenEncoding.DEFAULT,
    val tokenTree: TokenTreeNode = TokenTreeNode("", "", true, 0),
    val bytes: Int,
    /** Registro único das origens das instruções deste envio (S15), montado na mesma função. */
    val origins: List<InstructionOrigin> = emptyList(),
    /** Regras e seções da estrutura enviadas no system: origem legítima para a conferência (R5). */
    val systemContext: List<String> = emptyList(),
) {
    /** Texto mostrado na prévia: a mensagem que seria enviada. */
    val preview: String get() = bypass ?: user
}

/** Mascaramento de segredos. A implementação de produção é o core; testes injetam falhas. */
interface Redactor {
    fun text(text: String): RedactionReport

    fun attachment(name: String, text: String): RedactionReport
}

internal object CoreRedactor : Redactor {
    override fun text(text: String): RedactionReport = redactSecretsDetailed(text)

    override fun attachment(name: String, text: String): RedactionReport = redactAttachmentDetailed(name, text)
}

sealed interface PayloadResult {
    data class Ready(val payload: PreparedPayload) : PayloadResult

    /** Falha fechada: nada deve ser enviado. */
    data class Blocked(val reason: FailureReason) : PayloadResult
}

/**
 * Monta o envio a partir do rascunho. Função pura, sem I/O: mascara o rascunho e os anexos antes de
 * qualquer limite (um segredo não pode sobrar pela metade), aplica o orçamento do nível e monta o par
 * system/user pelo core. Uma falha de redação devolve [PayloadResult.Blocked].
 */
class PayloadBuilder(
    private val redactor: Redactor = CoreRedactor,
    private val variables: () -> Variables = { phoneVariables(LocalDateTime.now()) },
    /** Regras da biblioteca. Só as ligadas e aplicáveis ao projeto entram no envio (`ruleApplies`). */
    private val rules: () -> List<Rule> = { emptyList() },
    /** Projeto ativo opcional para resolver regras de escopo do projeto e registrar a origem. */
    private val activeProject: () -> OriginProject? = { null },
    /** Codificação BPE ativa para contagem e orçamento de tokens. */
    private val tokenEncoding: () -> TokenEncoding = { TokenEncoding.DEFAULT },
    /** Substituição opcional de orçamento de tokens sobre o nível selecionado. */
    private val customTokenBudget: () -> Int? = { null },
    /** Catálogo disponível para diretivas dinâmicas de Skills (embutidas + importadas). */
    private val availableSkills: () -> List<Skill> = { BuiltInSkills.all },
    /** Contratos opcionais por papel (C4.4). Vazio por padrão para não impor contratos a tarefas simples. */
    private val roleContracts: () -> List<RoleContract> = { emptyList() },
) {
    private data class RedactedInputs(
        val draftReport: RedactionReport,
        val priorReport: RedactionReport?,
        val refinementReport: RedactionReport?,
        val attachments: List<Pair<Attachment, RedactionReport>>,
    )

    private data class PackedSources(
        val fitted: List<Item>,
        val sources: List<PayloadSource>,
        val omitted: List<String>,
        val maskedTotal: Int,
    )

    private fun redactInputs(
        draft: Draft,
        priorResult: String?,
        refinement: String?,
    ): RedactedInputs? {
        // Variáveis resolvíveis (data e hora) entram antes da redação: o envio leva o texto final.
        return try {
            val expanded = expand(draft.text, variables())
            RedactedInputs(
                draftReport = redactor.text(expanded),
                priorReport = priorResult?.let { redactor.text(it) },
                refinementReport = refinement?.let { redactor.text(it) },
                attachments = draft.attachments.map { it to redactor.attachment(it.name, it.text) },
            )
        } catch (_: RuntimeException) {
            null
        }
    }

    private fun packSources(
        redacted: RedactedInputs,
        encoding: TokenEncoding,
        budgetTokens: Int,
    ): PackedSources {
        val items = redacted.attachments.map { (attachment, report) ->
            itemOf(
                id = attachment.id,
                kind = if (attachment.kind == AttachmentKind.File) FILE_KIND else SNIPPET_KIND,
                label = attachment.name,
                content = report.text,
                encoding = encoding,
            ).copy(secretsMasked = report.count, maskedSecrets = report.entries)
        }
        val fitted = fitBudgetWithReport(items, budgetTokens, encoding).kept
        val fittedById = fitted.associateBy { it.id }

        val sources = mutableListOf(
            PayloadSource(
                attachmentId = null,
                name = "",
                chars = codePointLength(redacted.draftReport.text),
                estimatedTokens = countTokens(redacted.draftReport.text, encoding),
                truncated = false,
                maskedSecrets = redacted.draftReport.count,
            ),
        )
        val omitted = mutableListOf<String>()
        var maskedTotal = redacted.draftReport.count +
            (redacted.priorReport?.count ?: 0) +
            (redacted.refinementReport?.count ?: 0)
        redacted.attachments.forEach { (attachment, report) ->
            val item = fittedById[attachment.id]
            if (item == null) {
                omitted += attachment.name
            } else {
                maskedTotal += report.count
                sources += PayloadSource(
                    attachmentId = attachment.id,
                    name = attachment.name,
                    chars = item.chars,
                    estimatedTokens = item.tokens,
                    truncated = item.note == TRIMMED_NOTE,
                    maskedSecrets = report.count,
                )
            }
        }
        return PackedSources(fitted, sources, omitted, maskedTotal)
    }

    fun build(
        draft: Draft,
        priorResult: String? = null,
        refinement: String? = null,
    ): PayloadResult {
        val redacted = redactInputs(draft, priorResult, refinement)
            ?: return PayloadResult.Blocked(FailureReason.RedactionFailed)

        val level = contextLevelOf(draft.level)
        val encoding = tokenEncoding()
        val budgetTokens = customTokenBudget() ?: level.budget
        val packed = packSources(redacted, encoding, budgetTokens)
        val style = draft.mode.style()
        val structure = draft.structureId?.let { findStructure(it, emptyList()) }
        val maskFn: (String) -> String = { text -> redactor.text(text).text }
        val projectCtx = resolveProjectContext(draft)
        val resolvedRules = InstructionResolver.resolveRules(
            rules = rules(),
            projectId = projectCtx.id,
            projectName = projectCtx.name,
            unavailableFiles = projectCtx.unavailableFiles,
            mask = maskFn,
        )
        val baseEnvelope = envelopeFor(
            text = redacted.draftReport.text,
            style = style,
            structure = structure,
            fitted = packed.fitted,
            activeRules = resolvedRules.activeTexts,
            priorResult = redacted.priorReport?.text,
            refinement = redacted.refinementReport?.text,
            forceNoBypass = draft.skillSelection != SkillSelectionMode.Off || draft.swarmSelection != SwarmSelectionMode.Off,
            target = draft.target,
        )
        val resolvedDirectives = when (val resolved = resolveDirectives(draft, baseEnvelope.activeCommand)) {
            is DirectivesResolution.Ready -> resolved
            is DirectivesResolution.Failed -> return PayloadResult.Blocked(resolved.reason)
        }
        val directiveContext = buildDirectiveOriginContext(resolvedDirectives)
        val envelope = Envelope(
            system = mergeSystemDirectives(baseEnvelope.system, directiveContext.allDirectives),
            user = baseEnvelope.user,
            activeCommand = baseEnvelope.activeCommand,
            bypass = baseEnvelope.bypass,
        )
        val safeProject = sanitizeProjectLabel(projectCtx.name ?: projectCtx.id, maskFn)
        val origins = buildOrigins(
            draft = draft,
            structure = structure,
            envelope = envelope,
            ruleOrigins = resolvedRules.origins,
            safeProject = safeProject,
            directives = directiveContext,
        )
        return PayloadResult.Ready(
            PreparedPayload(
                draftId = draft.id,
                revision = draft.revision,
                system = envelope.system,
                user = envelope.user,
                activeCommand = envelope.activeCommand,
                bypass = envelope.bypass,
                request = redacted.draftReport.text,
                level = level,
                sources = packed.sources,
                omittedSources = packed.omitted,
                maskedSecrets = packed.maskedTotal,
                usedChars = packed.fitted.sumOf(Item::chars),
                usedTokens = packed.fitted.sumOf(Item::tokens),
                budgetTokens = budgetTokens,
                tokenEncoding = encoding,
                tokenTree = buildTokenTree(packed.fitted, encoding, 0),
                bytes = (envelope.system + envelope.user).toByteArray(Charsets.UTF_8).size,
                origins = origins,
                systemContext = resolvedRules.activeTexts +
                    structure?.sections.orEmpty() +
                    directiveContext.userDirectives,
            ),
        )
    }

    private data class ProjectContext(
        val id: String?,
        val name: String?,
        val unavailableFiles: List<String>,
    )

    private fun resolveProjectContext(draft: Draft): ProjectContext {
        val proj = activeProject()
        val effectiveProjectId = draft.projectId ?: proj?.id
        val effectiveProjectName = when {
            draft.projectId == null -> proj?.name
            proj?.id == draft.projectId -> proj.name
            else -> null
        }
        // Pasta do projeto sem acesso: aparece como indisponível, fora dos ativos e do prompt.
        val unavailableFiles =
            if (proj != null && proj.id == effectiveProjectId && !proj.accessible) listOf("project-folder") else emptyList()
        return ProjectContext(effectiveProjectId, effectiveProjectName, unavailableFiles)
    }

    private data class DirectiveOriginContext(
        val skillDirective: String?,
        val swarmDirective: String?,
        val harmonyDirective: String?,
        val skillsCatalog: List<Skill>,
    ) {
        val userDirectives: List<String> = listOfNotNull(skillDirective, swarmDirective)
        val allDirectives: List<String> = userDirectives + listOfNotNull(harmonyDirective)
    }

    private fun buildDirectiveOriginContext(resolved: DirectivesResolution.Ready): DirectiveOriginContext {
        val harmony = if (resolved.skillDirective != null && resolved.swarmDirective != null) {
            HARMONY_DIRECTIVE
        } else {
            null
        }
        return DirectiveOriginContext(
            skillDirective = resolved.skillDirective,
            swarmDirective = resolved.swarmDirective,
            harmonyDirective = harmony,
            skillsCatalog = availableSkills(),
        )
    }

    private fun buildOrigins(
        draft: Draft,
        structure: Structure?,
        envelope: Envelope,
        ruleOrigins: List<InstructionOrigin>,
        safeProject: String?,
        directives: DirectiveOriginContext,
    ): List<InstructionOrigin> = buildList {
        add(
            InstructionOrigin(
                id = "editor:${draft.mode.name.lowercase()}",
                kind = OriginKind.InstrucaoInterna,
                source = OriginSource.Embutida,
                revision = skillDigest(envelope.system),
                project = safeProject,
                reason = OriginReason.PADRAO_EMBUTIDO,
            ),
        )
        if (structure != null) {
            add(
                InstructionOrigin(
                    id = "structure:${structure.id}",
                    kind = OriginKind.InstrucaoInterna,
                    source = OriginSource.Embutida,
                    revision = skillDigest(structure.sections.joinToString("\n")),
                    project = safeProject,
                    reason = OriginReason.ESTRUTURA_SELECIONADA,
                ),
            )
        }
        appendSkillOrigins(draft.skillSelection, directives, safeProject)
        appendSwarmOrigins(draft.swarmSelection, directives.swarmDirective, safeProject)
        if (directives.harmonyDirective != null) {
            add(
                InstructionOrigin(
                    id = "directive:harmony",
                    kind = OriginKind.InstrucaoInterna,
                    source = OriginSource.Embutida,
                    revision = skillDigest(directives.harmonyDirective),
                    project = safeProject,
                    reason = OriginReason.PADRAO_EMBUTIDO,
                ),
            )
        }
        addAll(ruleOrigins)
    }

    private fun MutableList<InstructionOrigin>.appendSkillOrigins(
        skillMode: SkillSelectionMode,
        directives: DirectiveOriginContext,
        safeProject: String?,
    ) {
        when (skillMode) {
            SkillSelectionMode.Off -> Unit
            SkillSelectionMode.Auto -> {
                val text = directives.skillDirective ?: return
                add(
                    InstructionOrigin(
                        id = "skill:auto",
                        kind = OriginKind.Skill,
                        source = OriginSource.Embutida,
                        revision = skillDigest(text),
                        project = safeProject,
                        reason = OriginReason.SKILL_ATIVA,
                    ),
                )
            }
            is SkillSelectionMode.Manual -> {
                add(skillOriginEntry(skillMode.skillId, directives.skillsCatalog, safeProject))
            }
            is SkillSelectionMode.Combined -> {
                skillMode.skillIds.distinct().forEach { id ->
                    add(skillOriginEntry(id, directives.skillsCatalog, safeProject))
                }
            }
        }
    }

    private fun MutableList<InstructionOrigin>.appendSwarmOrigins(
        swarmMode: SwarmSelectionMode,
        swarmDirective: String?,
        safeProject: String?,
    ) {
        val text = swarmDirective ?: return
        val rev = skillDigest(text)
        when (swarmMode) {
            SwarmSelectionMode.Off -> Unit
            SwarmSelectionMode.Auto -> add(swarmOriginEntry("swarm:auto", rev, safeProject))
            is SwarmSelectionMode.Manual -> add(swarmOriginEntry("swarm:${swarmMode.templateId.wireName}", rev, safeProject))
            is SwarmSelectionMode.Combined -> {
                swarmMode.templateIds.distinct().forEach { tid ->
                    add(swarmOriginEntry("swarm:${tid.wireName}", rev, safeProject))
                }
            }
        }
    }

    private fun swarmOriginEntry(id: String, revision: String, safeProject: String?) = InstructionOrigin(
        id = id,
        kind = OriginKind.InstrucaoInterna,
        source = OriginSource.Embutida,
        revision = revision,
        project = safeProject,
        reason = OriginReason.PADRAO_EMBUTIDO,
    )

    private fun skillOriginEntry(
        skillId: String,
        catalog: List<Skill>,
        safeProject: String?,
    ): InstructionOrigin {
        val found = catalog.firstOrNull { it.id == skillId }
        return if (found != null) {
            val source = when (found.origin) {
                io.github.playertwo1.promptlens.skills.SkillOrigin.BuiltIn -> OriginSource.Embutida
                io.github.playertwo1.promptlens.skills.SkillOrigin.Imported -> OriginSource.Importada
            }
            InstructionOrigin(
                id = "skill:${found.id}",
                kind = OriginKind.Skill,
                source = source,
                revision = found.digest,
                project = safeProject,
                reason = OriginReason.SKILL_ATIVA,
            )
        } else {
            InstructionOrigin(
                id = "skill:$skillId",
                kind = OriginKind.Skill,
                source = OriginSource.Indisponivel,
                revision = "",
                project = safeProject,
                reason = OriginReason.FONTE_INDISPONIVEL,
            )
        }
    }

    private class Envelope(
        val system: String,
        val user: String,
        val activeCommand: String?,
        val bypass: String?,
    )

    /**
     * Par system/user pelo core. O atalho do core (comando sozinho sem arquivos) não pode pular os
     * anexos incluídos: nesse caso o envelope é montado com as mesmas funções do core, sem atalho.
     */
    private fun envelopeFor(
        text: String,
        style: Style,
        structure: Structure?,
        fitted: List<Item>,
        activeRules: List<String>,
        priorResult: String? = null,
        refinement: String? = null,
        forceNoBypass: Boolean = false,
        target: OptimizationTarget = OptimizationTarget.USER_PROMPT,
    ): Envelope {
        val input = buildEnhanceInput(
            EnhanceParams(
                prompt = text,
                style = style,
                structure = structure,
                context = ContextBlock(items = fitted),
                rules = activeRules,
                priorResult = priorResult,
                refinement = refinement,
                target = target,
            ),
        )
        if (input.bypass == null || (fitted.isEmpty() && !forceNoBypass)) {
            return Envelope(input.system, input.user, input.activeCommand, input.bypass)
        }
        val system = buildSystemPrompt(
            SystemPromptInput(
                style = style,
                structure = structure,
                requestForLang = text,
                rules = activeRules,
                target = target,
            ),
        )
        val user = buildUserMessageWithRefinement(
            context = fitted,
            prompt = text,
            images = emptyList(),
            otherFiles = emptyList(),
            priorResult = priorResult,
            refinement = refinement,
            continuation = false,
            target = target,
        )
        return Envelope(system, user, null, null)
    }

    private sealed interface DirectivesResolution {
        data class Ready(
            val skillDirective: String?,
            val swarmDirective: String?,
        ) : DirectivesResolution

        data class Failed(val reason: FailureReason) : DirectivesResolution
    }

    /** Diretivas ativas de Skills e de Enxame, nessa ordem. Qualquer uma indisponível bloqueia o envio. */
    private fun resolveDirectives(draft: Draft, activeCommand: String?): DirectivesResolution {
        var skillDirective: String? = null
        if (draft.skillSelection != SkillSelectionMode.Off) {
            val skillResult = try {
                SkillDynamicPromptBuilder.resolveSystemDirective(
                    mode = draft.skillSelection,
                    availableSkills = availableSkills(),
                    redactor = redactor::text,
                )
            } catch (_: RuntimeException) {
                return DirectivesResolution.Failed(FailureReason.RedactionFailed)
            }
            when (skillResult) {
                SkillDynamicPromptBuilder.SkillDirectiveResult.Off -> Unit
                is SkillDynamicPromptBuilder.SkillDirectiveResult.Ready -> skillDirective = skillResult.directive
                is SkillDynamicPromptBuilder.SkillDirectiveResult.MissingSkills ->
                    return DirectivesResolution.Failed(FailureReason.SkillUnavailable)
            }
        }
        var swarmDirective: String? = null
        when (
            val swarmResult = SwarmDynamicPromptBuilder.resolveSystemDirective(
                mode = draft.swarmSelection,
                activeCommand = activeCommand,
                roleContracts = roleContracts(),
            )
        ) {
            SwarmDynamicPromptBuilder.SwarmDirectiveResult.Off -> Unit
            is SwarmDynamicPromptBuilder.SwarmDirectiveResult.Ready -> swarmDirective = swarmResult.directive
            SwarmDynamicPromptBuilder.SwarmDirectiveResult.EmptySelection ->
                return DirectivesResolution.Failed(FailureReason.SwarmUnavailable)
        }
        return DirectivesResolution.Ready(skillDirective, swarmDirective)
    }

    private fun mergeSystemDirectives(baseSystem: String, directives: List<String>): String {
        val extras = directives.map(String::trim).filter(String::isNotEmpty)
        if (extras.isEmpty()) return baseSystem
        return (listOf(baseSystem.trimEnd()) + extras).joinToString("\n\n")
    }

    private companion object {
        const val FILE_KIND = "file"
        const val SNIPPET_KIND = "snippet"
        const val TRIMMED_NOTE = "trimmed"

        /** Só com Skills e Enxame ativos juntos: um único prompt, sem duas respostas nem seções repetidas. */
        const val HARMONY_DIRECTIVE =
            "Skills e Enxame estão ativos juntos. Entregue um único prompt final: as Skills definem a estratégia do conteúdo e o Enxame define a equipe e a coordenação. Distribua as etapas das Skills entre os subagentes, sem repetir seções, e registre conflitos insolúveis em uma só seção `## Pontos em aberto`."
    }
}

/** Estilo do core para cada modo de melhoria da UI. */
internal fun EditorMode.style(): Style = when (this) {
    EditorMode.Auto -> Style.BALANCED
    EditorMode.BugFix -> Style.BUGFIX
    EditorMode.FeatureSpec -> Style.DETAILED
    EditorMode.Refactor -> Style.REFACTOR
}

/** Contagem de code points, a mesma unidade que o orçamento do core usa. */
internal fun codePointLength(text: String): Int = text.codePointCount(0, text.length)
