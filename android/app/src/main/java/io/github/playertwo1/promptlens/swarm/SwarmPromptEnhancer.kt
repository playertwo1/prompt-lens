package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.core.ContextLevel
import io.github.playertwo1.promptlens.core.SwarmPromptDraft
import io.github.playertwo1.promptlens.core.SwarmRenderMode
import io.github.playertwo1.promptlens.core.SwarmTarget
import io.github.playertwo1.promptlens.core.SwarmTemplateId
import io.github.playertwo1.promptlens.core.TeamworkPath
import io.github.playertwo1.promptlens.core.WorkspaceIsolation
import io.github.playertwo1.promptlens.core.redactSecretsDetailed
import io.github.playertwo1.promptlens.core.renderSwarmPrompt
import io.github.playertwo1.promptlens.core.sanitizeSubagentTarget
import io.github.playertwo1.promptlens.core.swarmTemplateSpec
import io.github.playertwo1.promptlens.editor.ImproveFailedException
import io.github.playertwo1.promptlens.editor.NoProviderException
import io.github.playertwo1.promptlens.editor.PreparedPayload
import io.github.playertwo1.promptlens.editor.PromptImprover
import io.github.playertwo1.promptlens.editor.ResultSource
import io.github.playertwo1.promptlens.skills.SkillTextCondenser

/** Motivo pelo qual o Enxame usou o template determinístico como fallback seguro. */
enum class SwarmFallbackReason {
    NoProvider,
    EmptyGoal,
    Failed,
}

/** Resultado da geração dinâmica de prompt de Enxame. */
sealed interface SwarmEnhanceResult {
    data class Enhanced(val text: String, val source: ResultSource) : SwarmEnhanceResult
    data class Fallback(val text: String, val reason: SwarmFallbackReason) : SwarmEnhanceResult

    val textValue: String
        get() = when (this) {
            is Enhanced -> text
            is Fallback -> text
        }
}

/**
 * Gera prompts de Enxame dinamicamente com IA usando a integração existente ([PromptImprover] / `AgentImprover`).
 *
 * Em vez de apenas colar o texto do usuário num molde fixo, envia o objetivo, fatias, restrições e contexto
 * (mascarados contra vazamento de segredos e condensados se muito longos) para a IA interpretar a intenção
 * e estruturar um prompt contextualizado, claro e acionável. Sem provedor configurado ou em falha, retorna
 * fallback seguro para [renderSwarmPrompt].
 */
class SwarmPromptEnhancer(
    private val improver: PromptImprover?,
    private val redact: (String) -> String = { redactSecretsDetailed(it).text },
) {
    suspend fun enhance(
        draft: SwarmPromptDraft,
        lang: String = "pt-BR",
        mode: SwarmRenderMode = SwarmRenderMode.PlainCopy,
    ): SwarmEnhanceResult {
        val fallbackText = renderSwarmPrompt(draft, lang, mode)
        if (draft.goal.isBlank() && draft.slices.none { it.owns.isNotBlank() }) {
            return SwarmEnhanceResult.Fallback(fallbackText, SwarmFallbackReason.EmptyGoal)
        }
        val activeImprover = improver
            ?: return SwarmEnhanceResult.Fallback(fallbackText, SwarmFallbackReason.NoProvider)

        val payload = buildPayload(draft, lang)
        return try {
            val improved = activeImprover.improve(payload)
            val cleaned = improved.text.trim()
            if (cleaned.isEmpty()) {
                SwarmEnhanceResult.Fallback(fallbackText, SwarmFallbackReason.Failed)
            } else {
                SwarmEnhanceResult.Enhanced(cleaned, improved.source)
            }
        } catch (_: NoProviderException) {
            SwarmEnhanceResult.Fallback(fallbackText, SwarmFallbackReason.NoProvider)
        } catch (_: ImproveFailedException) {
            SwarmEnhanceResult.Fallback(fallbackText, SwarmFallbackReason.Failed)
        }
    }

    internal fun buildPayload(draft: SwarmPromptDraft, lang: String): PreparedPayload {
        val pt = lang.trim().lowercase().let { it.isEmpty() || it.startsWith("pt") }
        val system = buildSystemPrompt(draft, pt)
        val user = buildUserPayload(draft, pt)
        val maskedRequest = redactSafe(draft.goal.trim())
        return PreparedPayload(
            draftId = "swarm-prompt",
            revision = 0L,
            system = system,
            user = user,
            activeCommand = null,
            bypass = null,
            request = maskedRequest,
            level = ContextLevel.Max,
            sources = emptyList(),
            omittedSources = emptyList(),
            maskedSecrets = if (maskedRequest != draft.goal.trim()) 1 else 0,
            usedChars = system.length + user.length,
            bytes = (system.toByteArray(Charsets.UTF_8).size + user.toByteArray(Charsets.UTF_8).size),
        )
    }

    private fun buildSystemPrompt(draft: SwarmPromptDraft, pt: Boolean): String {
        val spec = swarmTemplateSpec(draft.template)
        val leadCommand = leadCommandFor(draft, spec.command)
        val modeLabel = modeLabelFor(draft, pt)
        val targetLabel = targetLabelFor(draft.target)
        val lines = mutableListOf<String>()
        if (pt) {
            lines += "Você é um arquiteto especialista em prompts multiagente."
            lines += "Interprete a intenção, o domínio e o contexto do pedido do usuário e produza um prompt em Markdown pronto para uso."
            lines += "Regras essenciais:"
            lines += "- Preserve fielmente a intenção original, nomes próprios, caminhos de arquivo, tecnologias e restrições do usuário."
            lines += "- NÃO copie moldes genéricos mecanicamente: adapte o papel de cada agente, os riscos específicos, os casos de borda e os critérios de verificação ao conteúdo real recebido."
            lines += "- Melhore clareza, objetividade e estrutura executável."
            leadCommand?.let { lines += "- Comece o prompt com o comando `$it ` seguido do objetivo refinado." }
            lines += "- Modo selecionado: $modeLabel."
            lines += "- Destino: $targetLabel."
        } else {
            lines += "You are an expert multi-agent prompt architect."
            lines += "Interpret the user's actual intent, domain, and context and produce a ready-to-use Markdown prompt."
            lines += "Core rules:"
            lines += "- Faithfully preserve the user's original intent, proper nouns, file paths, technologies, and constraints."
            lines += "- Do NOT copy generic boilerplate mechanically: tailor each agent's role, specific risks, edge cases, and verification criteria to the actual input."
            lines += "- Improve clarity, specificity, and executable structure."
            leadCommand?.let { lines += "- Start the prompt with `$it ` followed by the refined goal." }
            lines += "- Selected mode: $modeLabel."
            lines += "- Target: $targetLabel."
        }
        appendModeRules(lines, draft, spec.readOnly, spec.supportsWorkspaceIsolation, spec.supportsVerifierModel, pt)
        lines += if (pt) {
            "- Responda SOMENTE com o prompt final em Markdown, no idioma do pedido, sem comentários antes ou depois."
        } else {
            "- Output ONLY the final Markdown prompt, in the same language as the request, with no preamble or commentary."
        }
        return lines.joinToString("\n")
    }

    private fun leadCommandFor(draft: SwarmPromptDraft, defaultCommand: String): String? = when {
        draft.target != SwarmTarget.Antigravity -> null
        draft.template == SwarmTemplateId.Subagents -> "@${sanitizeSubagentTarget(draft.subagentTarget)}"
        else -> defaultCommand
    }

    private fun modeLabelFor(draft: SwarmPromptDraft, pt: Boolean): String = when (draft.template) {
        SwarmTemplateId.SwarmParallelImpl -> if (pt) "implementação paralela com donos exclusivos" else "parallel implementation with exclusive ownership"
        SwarmTemplateId.SwarmCrossModel -> if (pt) "implementação com verificação entre modelos" else "implementation with cross-model verification"
        SwarmTemplateId.SwarmInvestigation -> if (pt) "investigação somente leitura por hipóteses" else "read-only hypothesis investigation"
        SwarmTemplateId.SwarmTestRepair -> if (pt) "reparo paralelo de testes falhando" else "parallel repair of failing tests"
        SwarmTemplateId.Boost -> if (pt) "refinamento iterativo com desafio adversarial" else "iterative refinement with adversarial challenge"
        SwarmTemplateId.Teamwork -> if (pt) "coordenação por marcos (${draft.teamworkPath.name})" else "milestone coordination (${draft.teamworkPath.name})"
        SwarmTemplateId.Subagents -> if (pt) "delegação focada para subagente isolado" else "focused delegation to an isolated subagent"
    }

    private fun targetLabelFor(target: SwarmTarget): String = when (target) {
        SwarmTarget.Antigravity -> "Antigravity"
        SwarmTarget.CodexSubagents -> "OpenAI Codex CLI (spawn_agent / wait)"
        SwarmTarget.ClaudeSubagents -> "Claude Code (Agent tool)"
        SwarmTarget.ClaudeAgentTeams -> "Claude Code Agent Teams"
    }

    private fun appendModeRules(
        lines: MutableList<String>,
        draft: SwarmPromptDraft,
        readOnly: Boolean,
        supportsWorkspaceIsolation: Boolean,
        supportsVerifierModel: Boolean,
        pt: Boolean,
    ) {
        if (readOnly) {
            lines += if (pt) {
                "- Este modo é SOMENTE LEITURA: proíba explicitamente editar arquivos."
            } else {
                "- This mode is READ-ONLY: explicitly forbid modifying files."
            }
        }
        if (draft.template == SwarmTemplateId.SwarmTestRepair) {
            lines += if (pt) {
                "- Proíba remover, ignorar ou enfraquecer asserções para passar testes."
            } else {
                "- Forbid deleting, skipping, or weakening assertions to make tests pass."
            }
        }
        if (draft.target == SwarmTarget.Antigravity && supportsWorkspaceIsolation) {
            lines += workspaceRuleLine(draft.workspaceIsolation, pt)
        }
        if (draft.target == SwarmTarget.Antigravity && supportsVerifierModel && draft.verifierModel.isNotBlank()) {
            val model = redactSafe(draft.verifierModel.trim())
            lines += if (pt) "- Modelo do verificador: `$model`." else "- Verifier model: `$model`."
        }
        if (draft.leanMode && (draft.template == SwarmTemplateId.Boost || draft.template == SwarmTemplateId.Teamwork)) {
            lines += if (pt) {
                "- Modo enxuto: omita seções cerimoniais desnecessárias e vá direto ao escopo, critérios e verificação."
            } else {
                "- Lean mode: omit ceremonial sections and go straight to scope, criteria, and verification."
            }
        }
        if (pt && draft.template == SwarmTemplateId.Teamwork && draft.teamworkPath == TeamworkPath.IterativeCoding) {
            lines += "- Prefira passos iterativos curtos em vez de muitos marcos."
        }
    }

    private fun workspaceRuleLine(isolation: WorkspaceIsolation, pt: Boolean): String = when {
        pt && isolation == WorkspaceIsolation.PerWorkerCopy ->
            "- Estratégia de workspace: cópias isoladas por worker (worktree/branch)."
        pt ->
            "- Estratégia de workspace: workspace compartilhado sem sobreposição de arquivos."
        isolation == WorkspaceIsolation.PerWorkerCopy ->
            "- Workspace strategy: isolated per-worker working copies (worktree/branch)."
        else ->
            "- Workspace strategy: shared workspace with no file overlap."
    }

    private fun buildUserPayload(draft: SwarmPromptDraft, pt: Boolean): String {
        val maskedGoal = SkillTextCondenser.condenseForBudget(
            redactSafe(draft.goal.trim()),
            SkillTextCondenser.SAFE_MODEL_CHARS / 2,
        )
        val sections = mutableListOf<String>()
        val goalHeading = if (pt) "### Objetivo informado pelo usuário" else "### User goal"
        val emptyGoal = if (pt) "(não informado)" else "(not provided)"
        sections += "$goalHeading\n${maskedGoal.ifEmpty { emptyGoal }}"
        formatSlicesSection(draft, pt)?.let { sections += it }
        formatConstraintsSection(draft, pt)?.let { sections += it }
        if (draft.verification.isNotBlank()) {
            val heading = if (pt) "### Verificação desejada" else "### Desired verification"
            sections += "$heading\n${redactSafe(draft.verification.trim())}"
        }
        formatTeamworkScopeSection(draft, pt)?.let { sections += it }
        formatContextNotesSection(draft, pt)?.let { sections += it }
        return sections.joinToString("\n\n")
    }

    private fun formatSlicesSection(draft: SwarmPromptDraft, pt: Boolean): String? {
        val slices = draft.slices.filter { it.owns.isNotBlank() }
        if (slices.isEmpty()) return null
        val heading = if (pt) "### Fatias / áreas" else "### Slices / areas"
        val body = slices.joinToString("\n") { slice ->
            val name = slice.name.trim().takeIf { it.isNotEmpty() }?.let { "${redactSafe(it)}: " }.orEmpty()
            val details = listOf(
                Triple(slice.avoid, "Não tocar", "Do not touch"),
                Triple(slice.dependsOn, "Depende de", "Depends on"),
                Triple(slice.doneWhen, "Pronto quando", "Done when"),
                Triple(slice.returns, "Entrega", "Returns"),
            ).filter { it.first.isNotBlank() }.joinToString("") { (value, ptLabel, enLabel) ->
                "\n  - ${if (pt) ptLabel else enLabel}: ${redactSafe(value.trim())}"
            }
            "- $name${redactSafe(slice.owns.trim())}$details"
        }
        return "$heading\n$body"
    }

    private fun formatConstraintsSection(draft: SwarmPromptDraft, pt: Boolean): String? {
        val constraints = draft.constraints.map { it.trim() }.filter { it.isNotEmpty() }
        if (constraints.isEmpty()) return null
        val heading = if (pt) "### Restrições" else "### Constraints"
        return "$heading\n" + constraints.joinToString("\n") { "- ${redactSafe(it)}" }
    }

    private fun formatTeamworkScopeSection(draft: SwarmPromptDraft, pt: Boolean): String? {
        if (draft.template != SwarmTemplateId.Teamwork) return null
        val lines = listOf(
            Triple(draft.teamworkDone, "Pronto quando", "Done when"),
            Triple(draft.teamworkKeep, "Manter", "Keep"),
            Triple(draft.teamworkCheck, "Verificar com", "Check with"),
        ).filter { it.first.isNotBlank() }.map { (value, ptLabel, enLabel) ->
            "- ${if (pt) ptLabel else enLabel}: ${redactSafe(value.trim())}"
        }
        if (lines.isEmpty()) return null
        val heading = if (pt) "### Escopo do Teamwork" else "### Teamwork scope"
        return "$heading\n${lines.joinToString("\n")}"
    }

    private fun formatContextNotesSection(draft: SwarmPromptDraft, pt: Boolean): String? {
        val notes = draft.contextNotes.mapNotNull { (label, body) ->
            val cleanBody = body.trim()
            if (cleanBody.isEmpty()) null else label.trim() to redactSafe(cleanBody)
        }
        if (notes.isEmpty()) return null
        val heading = if (pt) "### Contexto de referência" else "### Reference context"
        val combined = notes.joinToString("\n\n") { (label, body) ->
            if (label.isEmpty()) body else "#### ${redactSafe(label)}\n$body"
        }
        return "$heading\n${SkillTextCondenser.condenseForBudget(combined, SkillTextCondenser.SAFE_MODEL_CHARS / 2)}"
    }

    private fun redactSafe(text: String): String = redact(text)
}
