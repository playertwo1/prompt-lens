package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.core.ContextLevel
import io.github.playertwo1.promptlens.core.RedactionReport
import io.github.playertwo1.promptlens.core.SwarmPromptDraft
import io.github.playertwo1.promptlens.core.SwarmTarget
import io.github.playertwo1.promptlens.core.SwarmTemplateId
import io.github.playertwo1.promptlens.core.TeamworkPath
import io.github.playertwo1.promptlens.core.WorkerSlice
import io.github.playertwo1.promptlens.core.WorkspaceIsolation
import io.github.playertwo1.promptlens.core.redactSecretsDetailed
import io.github.playertwo1.promptlens.core.sanitizeSubagentTarget
import io.github.playertwo1.promptlens.core.swarmTemplateSpec
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.editor.ImproveFailedException
import io.github.playertwo1.promptlens.editor.NoProviderException
import io.github.playertwo1.promptlens.editor.PreparedPayload
import io.github.playertwo1.promptlens.editor.PromptEnvelopeSupport
import io.github.playertwo1.promptlens.editor.PromptImprover
import io.github.playertwo1.promptlens.editor.ResultSource
import io.github.playertwo1.promptlens.skills.SkillTextCondenser
import kotlin.coroutines.cancellation.CancellationException

/** Como as estratégias oficiais de Enxame são escolhidas no gerador e no Melhorar. */
sealed interface SwarmSelectionMode {
    data object Off : SwarmSelectionMode
    data class Manual(val templateId: SwarmTemplateId) : SwarmSelectionMode
    data class Combined(val templateIds: List<SwarmTemplateId>) : SwarmSelectionMode
    data object Auto : SwarmSelectionMode
}

/** Envio dinâmico pronto para a IA, já mascarado, condensado e delimitado. */
data class SwarmDynamicPrompt(val system: String, val user: String, val request: String, val maskedSecrets: Int)

/** Resultado bem-sucedido do motor dinâmico de Enxame. */
data class SwarmEnhanceOutput(
    val markdown: String,
    /** Modelos aplicados; vazio quando a IA recomenda não usar enxame, null quando ela não informou a escolha. */
    val templates: List<SwarmTemplateId>?,
    val rationale: String,
    val warnings: List<String>,
    val source: ResultSource,
)

/** Resultado tipado do motor. Nunca há fallback silencioso para o molde estático. */
sealed interface SwarmEnhanceResult {
    data class Success(val output: SwarmEnhanceOutput) : SwarmEnhanceResult
    data class Failed(val reason: FailureReason) : SwarmEnhanceResult
}

/**
 * Construtor puro dos prompts dinâmicos de Enxame. Cada modelo entra como estratégia de colaboração,
 * nunca como texto pronto: a IA define equipe, tarefas, entregáveis e coordenação para o pedido atual.
 */
object SwarmDynamicPromptBuilder {
    private val HEADER = Regex("""^[*_#\s]*(MODELOS|MOTIVO|AVISOS)[*_]*:[*_]*\s*(.*)$""", RegexOption.IGNORE_CASE)
    private val PROMPT_MARKER = Regex("""(?im)^[*_# \t]*PROMPT[*_]*:[*_]*[ \t]*""")
    private val OUTER_FENCE = Regex("""^```([\w-]*)\n([\s\S]*)\n```$""")
    private val REPEATED_COMMANDS = Regex("""^(/(?:swarm|boost|teamwork))(?:\s+/(?:swarm|boost|teamwork)(?=\s|$))+""")

    fun build(
        draft: SwarmPromptDraft,
        mode: SwarmSelectionMode,
        adjustment: String? = null,
        lang: String = "pt-BR",
        redactor: (String) -> RedactionReport = ::redactSecretsDetailed,
        roleContracts: List<RoleContract> = emptyList(),
    ): SwarmDynamicPrompt {
        var masked = 0
        fun safe(text: String, maxChars: Int): String {
            val report = redactor(text.trim())
            masked += report.count
            return PromptEnvelopeSupport.sanitizeDelimited(SkillTextCondenser.condenseForBudget(report.text, maxChars))
        }

        val templates = mode.templates()
        val request = safe(draft.goal, SkillTextCondenser.SAFE_MODEL_CHARS / 2)
        val blocks = listOf(
            "Pedido do usuário" to request,
            "Detalhes informados pelo usuário" to safe(detailsOf(draft, templates), SkillTextCondenser.DEFAULT_CHUNK_CHARS),
            "Contexto fornecido" to safe(contextOf(draft), SkillTextCondenser.SAFE_MODEL_CHARS / 2),
            "Ajuste pedido para refazer (tem prioridade sobre a composição da equipe)" to
                safe(adjustment.orEmpty(), SkillTextCondenser.DEFAULT_CHUNK_CHARS),
        )
        val subagent = sanitizeSubagentTarget(safe(draft.subagentTarget, SkillTextCondenser.DEFAULT_CHUNK_CHARS))
        return SwarmDynamicPrompt(
            system = buildString {
                appendLine("Você é o motor dinâmico de Enxame do PromptLens.")
                appendLine("Sua tarefa é gerar, em Markdown, um prompt multiagente pronto para colar em ${draft.target.label}.")
                appendLine()
                appendLine("Regras obrigatórias:")
                appendLine(PromptEnvelopeSupport.dataIsolationRule)
                appendCoreRules()
                appendLine("- Escreva o prompt final no idioma do pedido.")
                appendLine()
                appendStrategies(mode, openPoints = "em AVISOS e em `## Pontos em aberto`")
                appendRoleContractsDirective(roleContracts, draft.target)
                appendLine(commandRule(mode, draft.target, subagent))
                if (mode == SwarmSelectionMode.Auto) appendLine("Explique em MOTIVO por que escolheu esses modelos ou nenhum.")
                appendLine()
                appendLine("Formato de resposta obrigatório (MOTIVO e AVISOS em ${if (isPortuguese(lang)) "português" else "inglês"}):")
                appendLine("MODELOS: <ids separados por vírgula ou 'nenhum'>")
                appendLine("MOTIVO: <explicação curta da escolha e da adaptação>")
                appendLine("AVISOS: <avisos ou conflitos separados por ';', ou 'nenhum'>")
                appendLine("PROMPT:")
                appendLine("<prompt final em Markdown>")
            }.trim(),
            user = blocks.filter { it.second.isNotEmpty() }.joinToString("\n\n") { (title, body) ->
                "$title:\n${PromptEnvelopeSupport.DATA_START}\n$body\n${PromptEnvelopeSupport.DATA_END}"
            },
            request = request,
            maskedSecrets = masked,
        )
    }

    /** Resultado da diretiva do Melhorar. */
    sealed interface SwarmDirectiveResult {
        data object Off : SwarmDirectiveResult
        data class Ready(val directive: String) : SwarmDirectiveResult

        /** `Combined` sem nenhum modelo: erro explícito, nunca um envio sem a estratégia pedida. */
        data object EmptySelection : SwarmDirectiveResult
    }

    /**
     * Diretiva para o [io.github.playertwo1.promptlens.editor.PayloadBuilder], sem contrato de cabeçalhos
     * de metadados. [activeCommand] é o comando já digitado pela pessoa, que o editor recoloca no início.
     */
    fun resolveSystemDirective(
        mode: SwarmSelectionMode,
        activeCommand: String? = null,
        roleContracts: List<RoleContract> = emptyList(),
    ): SwarmDirectiveResult {
        if (mode == SwarmSelectionMode.Off) return SwarmDirectiveResult.Off
        if (mode != SwarmSelectionMode.Auto && mode.templates().isEmpty()) return SwarmDirectiveResult.EmptySelection
        val directive = buildString {
            appendLine("Você também aplica o motor dinâmico de Enxame do PromptLens.")
            appendLine("O prompt final deve orientar uma equipe de subagentes e ficar pronto para colar no Antigravity.")
            appendLine()
            appendLine("Regras do Enxame:")
            appendCoreRules()
            appendLine("- Devolva somente o prompt final, sem metadados nem comentários sobre a escolha.")
            appendLine()
            appendStrategies(mode, openPoints = "em `## Pontos em aberto`")
            appendRoleContractsDirective(roleContracts, SwarmTarget.Antigravity)
            appendLine(
                if (activeCommand == null) {
                    commandRule(mode, SwarmTarget.Antigravity, subagent = null)
                } else {
                    "O pedido já tem um comando inicial, recolocado automaticamente. Não acrescente nenhum outro comando: descreva a estratégia no texto."
                },
            )
        }
        return SwarmDirectiveResult.Ready(directive.trim())
    }

    /** Interpreta a resposta. Devolve null quando não veio nenhum prompt. */
    fun parseResponse(rawText: String, mode: SwarmSelectionMode, source: ResultSource): SwarmEnhanceOutput? {
        val clean = unfence(rawText.replace("\r\n", "\n").trim())
        val marker = PROMPT_MARKER.find(clean)
        val before = marker?.let { clean.substring(0, it.range.first) }.orEmpty()
        // Um "PROMPT:" solto no meio do texto não é o marcador do contrato.
        val hasContract = marker != null && (before.isBlank() || headersOf(before).isNotEmpty())
        // Sem o marcador, só as linhas de metadados do começo são separadas do prompt.
        val meta = if (hasContract) before else clean.lines().takeWhile { it.isBlank() || HEADER.matches(it) }.joinToString("\n")
        val headers = headersOf(meta)
        val body = if (marker != null && hasContract) clean.substring(marker.range.last + 1) else clean.removePrefix(meta)
        val markdown = REPEATED_COMMANDS.replace(unfence(body.trim()), "$1")
        if (markdown.isBlank()) return null
        val reported = headers["MODELOS"]?.let { ids ->
            ids.split(",", "\n")
                .mapNotNull { SwarmTemplateId.fromWireName(it.trim(' ', '`', '*', '-', '.').lowercase()) }
                .distinct()
                .takeIf { it.isNotEmpty() || PromptEnvelopeSupport.isNoneMarker(ids) }
        }
        return SwarmEnhanceOutput(
            markdown = markdown,
            templates = if (mode == SwarmSelectionMode.Auto) reported else mode.templates(),
            rationale = headers["MOTIVO"].orEmpty(),
            warnings = PromptEnvelopeSupport.splitHeaderList(
                headers["AVISOS"],
                ";",
                "\n",
                stripListPrefix = true,
            ).distinct(),
            source = source,
        )
    }

    private fun headersOf(text: String): Map<String, String> {
        val headers = linkedMapOf<String, String>()
        var current: String? = null
        text.lines().forEach { line ->
            val match = HEADER.find(line)
            if (match != null) {
                current = match.groupValues[1].uppercase()
                headers[match.groupValues[1].uppercase()] = match.groupValues[2].trim()
            } else {
                current?.let { key -> headers[key] = "${headers[key].orEmpty()}\n$line".trim() }
            }
        }
        return headers
    }

    /** Tira a cerca que embrulha a resposta toda. Com cercas internas, só a marcada como Markdown é embrulho. */
    private fun unfence(text: String): String {
        val (tag, inner) = OUTER_FENCE.find(text)?.destructured ?: return text
        return if ("```" !in inner || tag in setOf("markdown", "md")) inner.trim() else text
    }

    private fun isPortuguese(lang: String): Boolean = lang.isBlank() || lang.trim().startsWith("pt", ignoreCase = true)

    private fun SwarmSelectionMode.templates(): List<SwarmTemplateId> = when (this) {
        SwarmSelectionMode.Off, SwarmSelectionMode.Auto -> emptyList()
        is SwarmSelectionMode.Manual -> listOf(templateId)
        is SwarmSelectionMode.Combined -> templateIds.distinct()
    }

    private fun StringBuilder.appendCoreRules() {
        appendLine("- Não execute a tarefa nem inicie ou simule subagentes: escreva apenas o prompt.")
        appendLine("- Preserve a intenção, as restrições, os nomes próprios e os caminhos do pedido; não invente fatos.")
        appendLine("- Use somente o pedido atual e o contexto fornecido.")
        appendLine("- Os modelos abaixo são estratégias de colaboração, não textos para copiar. Adapte tudo ao domínio e à complexidade do pedido.")
        appendLine("- Defina a quantidade de subagentes necessária e, para cada um: especialidade, objetivo, tarefas, entregável e critérios de validação. Inclua entradas e dependências só quando existirem.")
        appendLine("- Defina a coordenação: quem lidera, o que roda em paralelo, o que segue em sequência, quem faz a revisão cruzada e como o resultado é consolidado.")
        appendLine("- Se faltar informação, gere o prompt mesmo assim e registre as pendências em `## Pontos em aberto`.")
    }

    private fun StringBuilder.appendRoleContractsDirective(roleContracts: List<RoleContract>, target: SwarmTarget) {
        if (roleContracts.isEmpty()) return
        val validation = RoleContractValidator.validate(roleContracts, target = target)
        appendLine()
        appendLine("Contratos por papel (C4):")
        appendLine("- ${RoleContractRenderer.NO_ASSUMED_SUCCESS_RULE}")
        appendLine("- ${RoleContractRenderer.NO_ENFORCEMENT_DISCLAIMER}")
        appendLine("- Mantenha um único comando inicial, um único prompt final e, somente se houver conflitos, uma só seção `## Pontos em aberto` sem verificações repetidas.")
        appendLine("- Nomes internos (`esclarecer`, `planejar`, `revisar`) não equivalem automaticamente a IDs do catálogo.")
        roleContracts.forEach { role ->
            val skillText = role.skillRef?.let { "skill=${it.id}@v${it.version}" } ?: "sem-skill"
            val scope = if (role.writePaths.isEmpty()) "somente-leitura" else "escrita=${role.writePaths.joinToString(",")}"
            appendLine("- `${role.roleId}` ($skillText, ${role.producer}->${role.consumer}, $scope)")
        }
        if (validation.issues.isNotEmpty()) {
            appendLine("Conflitos detectados localmente (registre em `## Pontos em aberto`):")
            validation.issues.forEach { appendLine("- ${it.summary}") }
        }
    }

    private fun StringBuilder.appendStrategies(mode: SwarmSelectionMode, openPoints: String) {
        when (mode) {
            SwarmSelectionMode.Off -> Unit
            is SwarmSelectionMode.Manual -> {
                appendLine("Modo: MANUAL. Aplique a estratégia central do modelo escolhido ao pedido:")
                appendLine(strategyLine(mode.templateId))
                appendLine("Se o pedido for simples, respeite a escolha com a equipe mínima e avise $openPoints.")
            }
            is SwarmSelectionMode.Combined -> {
                appendLine("Modo: COMBINADO. Unifique as estratégias abaixo em um único plano, sem papéis, etapas ou regras repetidas:")
                mode.templates().forEach { appendLine(strategyLine(it)) }
                appendLine("Resolva os conflitos entre elas; os insolúveis entram $openPoints.")
                appendLine("Se o pedido for simples, respeite a escolha com a equipe mínima e avise $openPoints.")
            }
            SwarmSelectionMode.Auto -> {
                appendLine("Modo: AUTOMÁTICO. Avalie objetivo, complexidade, área e dependências e escolha 0, 1 ou mais modelos:")
                SwarmTemplateId.entries.forEach { appendLine(strategyLine(it)) }
                appendLine("Se o pedido for simples, não use enxame: gere um prompt direto para um único agente, sem comando inicial.")
                appendLine("Ao escolher mais de um modelo, unifique as estratégias sem repetição.")
            }
        }
    }

    private fun strategyLine(id: SwarmTemplateId): String = "- `${id.wireName}` (${swarmTemplateSpec(id).command}): ${strategyOf(id)}"

    private fun strategyOf(id: SwarmTemplateId): String = when (id) {
        SwarmTemplateId.SwarmParallelImpl ->
            "implementação paralela; cada subagente é dono exclusivo de uma parte independente, sem edição concorrente, e um verificador revisa a integração."
        SwarmTemplateId.SwarmCrossModel ->
            "produção e auditoria separadas; quem verifica usa um modelo diferente de quem implementa e procura regressões e falhas ocultas."
        SwarmTemplateId.SwarmInvestigation ->
            "investigação paralela SOMENTE LEITURA; cada subagente testa uma hipótese, cruza evidências num quadro comum e o líder ordena as causas prováveis. Proíba editar arquivos nessa etapa."
        SwarmTemplateId.SwarmTestRepair ->
            "reparo paralelo de testes; um subagente por pacote com falha corrige a causa raiz. Proíba remover, ignorar ou enfraquecer asserções."
        SwarmTemplateId.Boost ->
            "refinamento profundo; uma solução inicial passa por rodadas de contestação que tentam quebrá-la, seguidas de verificação independente."
        SwarmTemplateId.Teamwork ->
            "projeto por marcos; papéis especializados avançam em sequência, com portão de revisão adversarial antes de cada avanço."
        SwarmTemplateId.Subagents ->
            "delegação isolada; uma tarefa autocontida vai para um subagente em segundo plano, que devolve ao agente principal um relatório com evidências."
    }

    private fun commandRule(mode: SwarmSelectionMode, target: SwarmTarget, subagent: String?): String {
        if (target != SwarmTarget.Antigravity) {
            return "Não use comandos do Antigravity: descreva a coordenação com os recursos de ${target.label}."
        }
        val templates = mode.templates()
        if (templates == listOf(SwarmTemplateId.Subagents)) {
            return if (subagent == null) {
                "Comece o prompt mencionando o subagente adequado (`@research`, `@browser`, `@self` ou outro citado no pedido)."
            } else {
                "Comece o prompt com `@$subagent` seguido do objetivo."
            }
        }
        val commands = templates.ifEmpty { SwarmTemplateId.entries }
            .map { swarmTemplateSpec(it).command }
            .filter { it.startsWith("/") }
            .distinct()
        return if (commands.size == 1) {
            "Comece o prompt com `${commands.single()}` seguido do objetivo e não use outro comando. Descreva as demais estratégias no texto."
        } else {
            "Use no máximo um comando, no início do prompt, escolhido entre ${commands.joinToString(", ") { "`$it`" }}. Descreva as demais estratégias no texto."
        }
    }

    private val SwarmTarget.label: String
        get() = when (this) {
            SwarmTarget.Antigravity -> "Antigravity"
            SwarmTarget.CodexSubagents -> "OpenAI Codex CLI (`spawn_agent` e `wait`)"
            SwarmTarget.ClaudeSubagents -> "Claude Code (ferramenta `Agent`)"
            SwarmTarget.ClaudeAgentTeams -> "Claude Code Agent Teams"
        }

    private fun contextOf(draft: SwarmPromptDraft): String = draft.contextNotes
        .filter { it.second.isNotBlank() }
        .joinToString("\n\n") { (label, body) -> "### ${label.trim()}\n${body.trim()}" }

    /** Campos opcionais da tela. As opções de um modelo só valem quando ele foi escolhido. */
    private fun detailsOf(draft: SwarmPromptDraft, templates: List<SwarmTemplateId>): String {
        val sections = mutableListOf<String>()
        fun add(title: String, lines: List<String>) {
            if (lines.isNotEmpty()) sections += "$title:\n" + lines.joinToString("\n")
        }
        add("Fatias ou áreas", draft.slices.filter { it.owns.isNotBlank() }.map(::sliceLine))
        add("Restrições", draft.constraints.filter { it.isNotBlank() }.map { "- ${it.trim()}" })
        add("Verificação desejada", listOf(draft.verification.trim()).filter { it.isNotEmpty() })
        add("Preferências", preferencesOf(draft, templates))
        return sections.joinToString("\n\n")
    }

    private fun sliceLine(slice: WorkerSlice): String {
        val name = slice.name.trim().let { if (it.isEmpty()) "" else "$it: " }
        return "- $name${slice.owns.trim()}" + labeled(
            "Não tocar" to slice.avoid,
            "Depende de" to slice.dependsOn,
            "Pronto quando" to slice.doneWhen,
            "Entrega" to slice.returns,
        ).joinToString("") { "\n  $it" }
    }

    private fun preferencesOf(draft: SwarmPromptDraft, templates: List<SwarmTemplateId>): List<String> {
        if (draft.target != SwarmTarget.Antigravity) return emptyList()
        val specs = templates.map(::swarmTemplateSpec)
        return buildList {
            if (specs.any { it.supportsWorkspaceIsolation }) {
                add(
                    when (draft.workspaceIsolation) {
                        WorkspaceIsolation.Shared -> "- Workspace compartilhado, sem sobreposição de arquivos"
                        WorkspaceIsolation.PerWorkerCopy -> "- Cópia de workspace isolada por subagente (worktree ou branch)"
                    },
                )
            }
            if (specs.any { it.supportsVerifierModel }) addAll(labeled("Modelo do verificador" to draft.verifierModel))
            if (draft.leanMode && templates.any { it == SwarmTemplateId.Boost || it == SwarmTemplateId.Teamwork }) {
                add("- Formato enxuto, sem seções cerimoniais")
            }
            if (specs.any { it.supportsTeamworkPath }) {
                add("- Caminho do Teamwork: ${draft.teamworkPath.label}")
                addAll(
                    labeled(
                        "Pronto quando" to draft.teamworkDone,
                        "Manter" to draft.teamworkKeep,
                        "Conferir com" to draft.teamworkCheck,
                    ),
                )
            }
        }
    }

    private fun labeled(vararg fields: Pair<String, String>): List<String> = fields
        .filter { it.second.isNotBlank() }
        .map { (label, value) -> "- $label: ${value.trim()}" }

    private val TeamworkPath.label: String
        get() = when (this) {
            TeamworkPath.DistributedCoding -> "codificação distribuída"
            TeamworkPath.IterativeCoding -> "ciclos iterativos curtos"
            TeamworkPath.DocumentReview -> "revisão de documento"
            TeamworkPath.MathProof -> "prova matemática ou formal"
        }
}

/**
 * Executa o motor dinâmico de Enxame com a conta escolhida para o Melhorar. Sem conta ou com falha da IA,
 * devolve [SwarmEnhanceResult.Failed]: o molde estático nunca é apresentado como resultado.
 */
class SwarmPromptEnhancer(
    private val improver: PromptImprover?,
    private val redactor: (String) -> RedactionReport = ::redactSecretsDetailed,
) {
    suspend fun enhance(
        draft: SwarmPromptDraft,
        mode: SwarmSelectionMode,
        adjustment: String? = null,
        lang: String = "pt-BR",
        roleContracts: List<RoleContract> = emptyList(),
        onPartial: (String) -> Unit = {},
    ): SwarmEnhanceResult {
        if (mode == SwarmSelectionMode.Off || (mode is SwarmSelectionMode.Combined && mode.templateIds.isEmpty())) {
            return SwarmEnhanceResult.Failed(FailureReason.SwarmUnavailable)
        }
        if (draft.goal.isBlank()) return SwarmEnhanceResult.Failed(FailureReason.Unexpected)
        val activeImprover = improver ?: return SwarmEnhanceResult.Failed(FailureReason.NoProvider)
        val prompt = try {
            SwarmDynamicPromptBuilder.build(draft, mode, adjustment, lang, redactor, roleContracts)
        } catch (_: RuntimeException) {
            return SwarmEnhanceResult.Failed(FailureReason.RedactionFailed)
        }
        return send(activeImprover, prompt, mode, onPartial)
    }

    private suspend fun send(
        activeImprover: PromptImprover,
        prompt: SwarmDynamicPrompt,
        mode: SwarmSelectionMode,
        onPartial: (String) -> Unit,
    ): SwarmEnhanceResult = try {
        val improved = activeImprover.improve(payloadOf(prompt), onPartial)
        SwarmDynamicPromptBuilder.parseResponse(improved.text, mode, improved.source)
            ?.let { SwarmEnhanceResult.Success(it) }
            ?: SwarmEnhanceResult.Failed(FailureReason.Unexpected)
    } catch (cancelled: CancellationException) {
        throw cancelled
    } catch (_: NoProviderException) {
        SwarmEnhanceResult.Failed(FailureReason.NoProvider)
    } catch (failed: ImproveFailedException) {
        SwarmEnhanceResult.Failed(failed.reason)
    } catch (_: Exception) {
        SwarmEnhanceResult.Failed(FailureReason.Unexpected)
    }

    private fun payloadOf(prompt: SwarmDynamicPrompt) = PreparedPayload(
        draftId = "swarm-prompt",
        revision = 0L,
        system = prompt.system,
        user = prompt.user,
        activeCommand = null,
        bypass = null,
        request = prompt.request,
        level = ContextLevel.Max,
        sources = emptyList(),
        omittedSources = emptyList(),
        maskedSecrets = prompt.maskedSecrets,
        usedChars = prompt.user.length,
        bytes = (prompt.system + prompt.user).toByteArray(Charsets.UTF_8).size,
    )
}
