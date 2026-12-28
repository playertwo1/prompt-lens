package io.github.playertwo1.promptlens.skills

import io.github.playertwo1.promptlens.agent.history.Decoded
import io.github.playertwo1.promptlens.agent.history.flag
import io.github.playertwo1.promptlens.agent.history.long
import io.github.playertwo1.promptlens.agent.history.str
import io.github.playertwo1.promptlens.agent.history.strOrNull
import io.github.playertwo1.promptlens.agent.history.versioned
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put

const val INTERVIEW_SCHEMA_VERSION = 1

data class SkillRef(val id: String, val version: Int, val digest: String? = null)

enum class InterviewStatus { Active, Paused, Done }

/** [Review]: já tem resposta, mas uma decisão da qual depende mudou ou ficou incompatível. */
enum class DecisionStatus { Pending, Decided, Review }

enum class DimensionId(val wire: String) {
    Objetivo("objetivo"),
    Atores("atores"),
    Dados("dados"),
    Permissoes("permissoes"),
    Falhas("falhas"),
    Sucesso("sucesso"),
    ;

    companion object {
        fun fromWire(raw: String): DimensionId? = entries.firstOrNull { it.wire == raw.trim().lowercase() }
    }
}

enum class DimensionState(val wire: String) {
    Clara("clara"),
    Parcial("parcial"),
    Ausente("ausente"),
    ;

    companion object {
        fun fromWire(raw: String): DimensionState? = entries.firstOrNull { it.wire == raw.trim().lowercase() }
    }
}

/** Avaliação de uma dimensão do pedido. Citação só vale se existir literalmente no pedido ou em uma resposta. */
data class DimensionAssessment(
    val id: DimensionId,
    val state: DimensionState,
    val quote: String? = null,
)

/** Controle de ciclo de perguntas novas (S12). Ao atingir [limit], só uma nova rodada explícita continua. */
data class InterviewCycle(
    val asked: Int = 0,
    val limit: Int = Interview.DEFAULT_CYCLE_LIMIT,
) {
    val reachedLimit: Boolean get() = limit > 0 && asked >= limit
}

/** Parecer sobre uma ideia (S11). [recommendation] é do modelo; [verdict] é sempre escolha da pessoa. */
enum class AssessmentVerdict(val wire: String) {
    Avancar("avancar"),
    Experimentar("experimentar"),
    Adiar("adiar"),
    Encerrar("encerrar"),
    ;

    companion object {
        fun fromWire(raw: String): AssessmentVerdict? = entries.firstOrNull { it.wire == raw.trim().lowercase() }
    }
}

data class AssessmentFact(val text: String, val source: String)

data class AssessmentExperiment(val action: String, val abandon: String)

data class IdeaAssessment(
    val facts: List<AssessmentFact> = emptyList(),
    val assumptions: List<String> = emptyList(),
    val gaps: List<String> = emptyList(),
    val experiment: AssessmentExperiment? = null,
    val recommendation: AssessmentVerdict? = null,
    val verdict: AssessmentVerdict? = null,
    val reason: String? = null,
    val basedOn: Int = 0,
    val specSessionId: String? = null,
) {
    /** Todo fato sem fonte autorizada vira suposição. */
    fun normalized(): IdeaAssessment {
        val validFacts = mutableListOf<AssessmentFact>()
        val extraAssumptions = mutableListOf<String>()
        facts.forEach { f ->
            val text = f.text.trim()
            val source = f.source.trim()
            if (text.isEmpty()) return@forEach
            if (source.isEmpty()) extraAssumptions += text else validFacts += AssessmentFact(text, source)
        }
        val cleanAssumptions = (assumptions.map { it.trim() }.filter { it.isNotEmpty() } + extraAssumptions).distinct()
        val cleanGaps = gaps.map { it.trim() }.filter { it.isNotEmpty() }.distinct()
        val cleanExperiment = experiment?.let { e ->
            val a = e.action.trim()
            val ab = e.abandon.trim()
            if (a.isEmpty() && ab.isEmpty()) null else AssessmentExperiment(a, ab)
        }
        return copy(
            facts = validFacts.distinct(),
            assumptions = cleanAssumptions,
            gaps = cleanGaps,
            experiment = cleanExperiment,
            reason = reason?.trim()?.ifEmpty { null },
            specSessionId = specSessionId?.trim()?.ifEmpty { null },
        )
    }

    fun isEmpty(): Boolean = facts.isEmpty() &&
        assumptions.isEmpty() &&
        gaps.isEmpty() &&
        experiment == null &&
        recommendation == null &&
        verdict == null &&
        reason == null &&
        specSessionId == null
}

/** Tipo de achado na revisão de qualidade do pedido (S13). */
enum class FindingKind(val wire: String) {
    Ausencia("ausencia"),
    Ambiguidade("ambiguidade"),
    Contradicao("contradicao"),
    ;

    companion object {
        fun fromWire(raw: String): FindingKind? = entries.firstOrNull { it.wire == raw.trim().lowercase() }
    }
}

/** Estado de um achado de qualidade (S13). [Inaplicavel] exige justificativa em [QualityFinding.note]. */
enum class FindingStatus(val wire: String) {
    Pendente("pendente"),
    Corrigido("corrigido"),
    Inaplicavel("inaplicavel"),
    ;

    companion object {
        fun fromWire(raw: String): FindingStatus? = entries.firstOrNull { it.wire == raw.trim().lowercase() }
    }
}

data class QualityFinding(
    val id: String,
    val kind: FindingKind,
    val domain: String,
    val quote: String? = null,
    val why: String,
    val question: String,
    val status: FindingStatus = FindingStatus.Pendente,
    val note: String? = null,
)

/** Diagnóstico de um bug (S14): separa evidências, hipótese, hipótese rival e instruções de coleta. */
data class BugDiagnosis(
    val evidence: List<String> = emptyList(),
    val hypothesis: String? = null,
    val rival: String? = null,
    val certain: Boolean = false,
    val collect: List<String> = emptyList(),
) {
    fun isEmpty(): Boolean = evidence.isEmpty() && hypothesis.isNullOrBlank() && rival.isNullOrBlank() && collect.isEmpty()
}

/** Prova de teste antes ou depois da correção (S14). */
data class RegressionProof(
    val config: String,
    val result: String,
) {
    val isFail: Boolean get() = result.trim().lowercase() in FAIL_RESULTS
    val isPass: Boolean get() = result.trim().lowercase() in PASS_RESULTS

    companion object {
        private val FAIL_RESULTS = setOf("fail", "failed", "falhou", "falha")
        private val PASS_RESULTS = setOf("pass", "passed", "passou", "ok")
    }
}

/** Investigação de bug (S14). Sem passos e observado, só coleta e causa incerta; correção exige [approved]. */
data class BugInvestigation(
    val version: String? = null,
    val environment: String? = null,
    val steps: String? = null,
    val expected: String? = null,
    val observed: String? = null,
    val frequency: String? = null,
    val diagnosis: BugDiagnosis? = null,
    val approved: Boolean = false,
    val before: RegressionProof? = null,
    val after: RegressionProof? = null,
) {
    val hasReproduction: Boolean get() = !steps.isNullOrBlank() && !observed.isNullOrBlank()

    /** Só há o que aprovar com reprodução e um diagnóstico na tela. */
    val canApprove: Boolean get() = hasReproduction && diagnosis != null

    /** Regressão comprovada só com antes e depois na mesma configuração, falhou antes e passou depois. */
    val regressionProven: Boolean
        get() {
            val b = before ?: return false
            val a = after ?: return false
            val bConfig = b.config.trim()
            val aConfig = a.config.trim()
            return bConfig.isNotEmpty() && bConfig.equals(aConfig, ignoreCase = true) && b.isFail && a.isPass
        }

    fun normalized(): BugInvestigation {
        val cleanSteps = steps?.trim()?.ifEmpty { null }
        val cleanObserved = observed?.trim()?.ifEmpty { null }
        val repro = cleanSteps != null && cleanObserved != null
        val cleanDiagnosis = diagnosis?.let { d ->
            val ev = d.evidence.map { it.trim() }.filter { it.isNotEmpty() }.distinct()
            val col = d.collect.map { it.trim() }.filter { it.isNotEmpty() }.distinct()
            if (!repro) {
                BugDiagnosis(
                    evidence = ev,
                    hypothesis = null,
                    rival = null,
                    certain = false,
                    collect = col,
                )
            } else {
                BugDiagnosis(
                    evidence = ev,
                    hypothesis = d.hypothesis?.trim()?.ifEmpty { null },
                    rival = d.rival?.trim()?.ifEmpty { null },
                    certain = d.certain && ev.isNotEmpty(),
                    collect = col,
                )
            }
        }?.takeIf { !it.isEmpty() }
        val cleanBefore = before?.let { p ->
            val c = p.config.trim()
            val r = p.result.trim()
            if (c.isEmpty() && r.isEmpty()) null else RegressionProof(c, r)
        }
        val cleanAfter = after?.let { p ->
            val c = p.config.trim()
            val r = p.result.trim()
            if (c.isEmpty() && r.isEmpty()) null else RegressionProof(c, r)
        }
        return copy(
            version = version?.trim()?.ifEmpty { null },
            environment = environment?.trim()?.ifEmpty { null },
            steps = cleanSteps,
            expected = expected?.trim()?.ifEmpty { null },
            observed = cleanObserved,
            frequency = frequency?.trim()?.ifEmpty { null },
            diagnosis = cleanDiagnosis,
            approved = approved && repro && cleanDiagnosis != null,
            before = cleanBefore,
            after = cleanAfter,
        )
    }

    fun isEmpty(): Boolean = version == null &&
        environment == null &&
        steps == null &&
        expected == null &&
        observed == null &&
        frequency == null &&
        diagnosis == null &&
        !approved &&
        before == null &&
        after == null
}

data class DecisionOption(val title: String, val detail: String = "")

data class Decision(
    val id: String,
    val question: String,
    /** Por que a pergunta importa ou, no Grill Me, o contraexemplo. */
    val context: String = "",
    val recommendation: String? = null,
    val why: String? = null,
    val options: List<DecisionOption> = emptyList(),
    val answer: String? = null,
    val reason: String? = null,
    val status: DecisionStatus = DecisionStatus.Pending,
    /** O usuário escolheu deixar em aberto. */
    val skipped: Boolean = false,
    val revision: Int = 0,
    val dependsOn: List<String> = emptyList(),
    /** Skill que levantou a decisão. */
    val skillId: String? = null,
    /** Impacto da lacuna na solução, de 1 (menor) a 3 (maior). */
    val impact: Int? = null,
) {
    /** Alternativas que o usuário não escolheu. Continuam no registro. */
    val discarded: List<DecisionOption>
        get() = if (answer == null) emptyList() else options.filter { it.title != answer }
}

/** Texto produzido por Planejar ou Revisar. [basedOn] é a revisão das decisões usadas nele. */
data class Proposal(val messageId: String, val skillId: String, val basedOn: Int, val edited: String? = null)

/**
 * Registro das decisões de uma conversa com skill. É imutável e não chama a rede: a IA só acrescenta perguntas,
 * nunca muda uma resposta do usuário.
 */
data class Interview(
    val skill: SkillRef,
    val goal: String,
    val status: InterviewStatus = InterviewStatus.Active,
    val decisions: List<Decision> = emptyList(),
    /** Pergunta na tela. Nulo enquanto a próxima não chega. */
    val currentId: String? = null,
    /** A IA avisou que não há lacuna crítica sem resposta. */
    val exhausted: Boolean = false,
    /** Cresce a cada resposta do usuário. */
    val revision: Int = 0,
    /** Cresce quando a pessoa troca a versão do roteiro, independente de [revision]. */
    val scriptRevision: Int = 0,
    val proposal: Proposal? = null,
    val dimensions: List<DimensionAssessment> = emptyList(),
    val cycle: InterviewCycle? = null,
    val assessment: IdeaAssessment? = null,
    val findings: List<QualityFinding> = emptyList(),
    val bug: BugInvestigation? = null,
    /** Ids selecionados para a próxima reavaliação seletiva (S13). Não é gravado em disco. */
    val reevaluateIds: List<String> = emptyList(),
) {
    val current: Decision? get() = decisions.firstOrNull { it.id == currentId }
    val decided: List<Decision> get() = decisions.filter { it.status == DecisionStatus.Decided }
    val open: List<Decision> get() = decisions.filter { it.status != DecisionStatus.Decided }
    val pendingFindings: List<QualityFinding> get() = findings.filter { it.status == FindingStatus.Pendente }
    val pendingByImpact: List<Decision>
        get() = decisions.filter { it.status == DecisionStatus.Pending }.sortedByDescending { it.impact ?: 0 }
    val proposalStale: Boolean get() = proposal != null && proposal.basedOn != revision

    /** Atualiza a referência do roteiro (S8) e soma 1 na revisão do roteiro, sem mexer na revisão das respostas. */
    fun useSkill(ref: SkillRef): Interview = copy(skill = ref, scriptRevision = scriptRevision + 1)

    /** Inicia uma nova rodada de perguntas por toque explícito da pessoa. */
    fun startNewRound(): Interview = copy(
        cycle = InterviewCycle(asked = 0, limit = cycle?.limit ?: DEFAULT_CYCLE_LIMIT),
        exhausted = false,
    )

    /** Registra o parecer escolhido pela pessoa (S11). Decisão vazia mantém a revisão intacta. */
    fun recordVerdict(verdict: AssessmentVerdict?, reason: String? = null): Interview {
        val current = assessment ?: IdeaAssessment(basedOn = revision)
        val cleanReason = reason?.trim()?.ifEmpty { null }
        if (verdict == null) {
            return copy(assessment = current.copy(verdict = null, reason = cleanReason ?: current.reason).normalized())
        }
        return copy(
            assessment = current.copy(
                verdict = verdict,
                reason = cleanReason,
                basedOn = revision,
            ).normalized(),
            revision = revision + 1,
        )
    }

    /** Vincula a sessão de especificação aberta a partir de um parecer "avancar" (S11). */
    fun linkSpecSession(specSessionId: String): Interview {
        val current = assessment ?: return this
        if (current.verdict != AssessmentVerdict.Avancar) return this
        return copy(assessment = current.copy(specSessionId = specSessionId))
    }

    /** Aplica uma correção aceita pela pessoa após ver a diferença e marca o achado como corrigido (S13). */
    fun fixFinding(findingId: String, updatedGoal: String, note: String? = null): Interview {
        val cleanGoal = updatedGoal.trim().ifEmpty { return this }
        if (findings.none { it.id == findingId }) return this
        val cleanNote = note?.trim()?.ifEmpty { null }
        return copy(
            goal = cleanGoal,
            findings = findings.map { f ->
                if (f.id == findingId) f.copy(status = FindingStatus.Corrigido, note = cleanNote ?: f.note) else f
            },
            revision = revision + 1,
        )
    }

    /** Marca um achado como inaplicável (S13). Exige motivo não vazio. */
    fun markFindingInapplicable(findingId: String, note: String): Interview? {
        val cleanNote = note.trim().ifEmpty { return null }
        if (findings.none { it.id == findingId }) return null
        return copy(
            findings = findings.map { f ->
                if (f.id == findingId) f.copy(status = FindingStatus.Inaplicavel, note = cleanNote) else f
            },
            revision = revision + 1,
        )
    }

    /** Mantém um achado explicitamente pendente (S13). */
    fun keepFindingPending(findingId: String): Interview {
        if (findings.none { it.id == findingId }) return this
        return copy(
            findings = findings.map { f ->
                if (f.id == findingId) f.copy(status = FindingStatus.Pendente, note = null) else f
            },
            revision = revision + 1,
        )
    }

    /** Achados afetados para reavaliação seletiva (S13). */
    fun affectedFindings(ids: Collection<String>? = null): List<QualityFinding> {
        if (!ids.isNullOrEmpty()) {
            val wanted = ids.toSet()
            return findings.filter { it.id in wanted }
        }
        return findings.filter { it.status == FindingStatus.Pendente }
    }

    /** Prepara o conjunto exato de achados que será enviado na próxima reavaliação (S13). */
    fun prepareReevaluation(ids: Collection<String>? = null): Interview {
        val selected = affectedFindings(ids).map { it.id }
        return copy(reevaluateIds = selected)
    }

    /** Atualiza os campos do relato de bug informados pela pessoa (S14). */
    fun updateBugReport(
        version: String? = bug?.version,
        environment: String? = bug?.environment,
        steps: String? = bug?.steps,
        expected: String? = bug?.expected,
        observed: String? = bug?.observed,
        frequency: String? = bug?.frequency,
    ): Interview {
        val current = (bug ?: BugInvestigation()).normalized()
        val updated = current.copy(
            version = version,
            environment = environment,
            steps = steps,
            expected = expected,
            observed = observed,
            frequency = frequency,
        ).normalized()
        if (updated == current) return this
        // A aprovação valia para o relato anterior: mudou o relato, a pessoa decide de novo.
        return copy(bug = updated.copy(approved = false), revision = revision + 1)
    }

    /** Aprova ou recusa explicitamente o diagnóstico antes da proposta de correção (S14). */
    fun approveBugDiagnosis(approved: Boolean): Interview {
        val current = bug ?: return this
        if (approved && !current.normalized().canApprove) return this
        return copy(
            bug = current.copy(approved = approved).normalized(),
            status = if (!approved) InterviewStatus.Done else status,
            revision = revision + 1,
        )
    }

    /** Registra prova de teste anterior ou posterior (S14). Regressão só é comprovada com ambas na mesma config. */
    fun recordBugProof(before: RegressionProof? = bug?.before, after: RegressionProof? = bug?.after): Interview {
        val current = bug ?: BugInvestigation()
        return copy(
            bug = current.copy(before = before, after = after).normalized(),
            revision = revision + 1,
        )
    }

    /** Registra a resposta. Se ela mudou, o que dependia da anterior volta para revisão. */
    fun answer(id: String, answer: String, reason: String? = null): Interview {
        val old = decisions.firstOrNull { it.id == id } ?: return this
        val text = answer.trim().ifEmpty { return this }
        val affected = if (old.answer != null && old.answer != text) dependentsOf(id) else emptySet()
        return copy(
            decisions = decisions.map { d ->
                when {
                    d.id == id -> d.copy(
                        answer = text,
                        reason = reason?.trim()?.ifEmpty { null },
                        status = DecisionStatus.Decided,
                        skipped = false,
                        revision = d.revision + 1,
                    )
                    d.id in affected && d.status == DecisionStatus.Decided -> d.copy(status = DecisionStatus.Review)
                    else -> d
                }
            },
            currentId = if (currentId == id) null else currentId,
            revision = revision + 1,
            exhausted = exhausted && affected.isEmpty(),
        )
    }

    /** Confirma, sem mudar, uma resposta que estava em revisão. */
    fun keep(id: String): Interview {
        val decision = decisions.firstOrNull { it.id == id && it.status == DecisionStatus.Review } ?: return this
        return answer(id, decision.answer.orEmpty(), decision.reason)
    }

    fun skip(id: String): Interview = copy(
        decisions = decisions.map { if (it.id == id && it.status == DecisionStatus.Pending) it.copy(skipped = true) else it },
        currentId = if (currentId == id) null else currentId,
        revision = revision + 1,
    )

    /** Volta a uma decisão anterior para corrigir. */
    fun revisit(id: String): Interview = if (decisions.any { it.id == id }) copy(currentId = id) else this

    /** Todas as decisões que dependem de [id], direta ou indiretamente. */
    fun dependentsOf(id: String): Set<String> {
        val found = LinkedHashSet<String>()
        var frontier = setOf(id)
        while (frontier.isNotEmpty()) {
            frontier = decisions.filter { d -> d.id !in found && d.id != id && d.dependsOn.any(frontier::contains) }
                .map { it.id }.toSet()
            found += frontier
        }
        return found
    }

    /** Acrescenta o que a IA perguntou. Decisões já respondidas ficam como o usuário deixou. */
    fun merge(reply: SkillReply): Interview {
        val byId = LinkedHashMap(decisions.associateBy { it.id })

        // resolved só retira pergunta pendente, nunca respondida nem adiada pela pessoa.
        val removedIds = HashSet<String>()
        reply.resolved.forEach { id ->
            val existing = byId[id]
            if (existing != null && existing.status == DecisionStatus.Pending && existing.answer == null && !existing.skipped) {
                byId.remove(id)
                removedIds += id
            }
        }
        if (removedIds.isNotEmpty()) {
            byId.keys.toList().forEach { id ->
                val d = byId.getValue(id)
                if (d.dependsOn.any(removedIds::contains)) {
                    byId[id] = d.copy(dependsOn = d.dependsOn.filterNot(removedIds::contains))
                }
            }
        }

        val round = (reply.gaps + listOfNotNull(reply.next))
            .filter { it.id !in removedIds && byId[it.id]?.status != DecisionStatus.Decided }
        round.forEach { incoming ->
            val known = byId[incoming.id]
            if (known == null && byId.size >= MAX_DECISIONS) return@forEach
            byId[incoming.id] = if (known == null) {
                incoming.copy(dependsOn = emptyList(), skillId = skill.id)
            } else {
                known.copy(
                    question = incoming.question,
                    context = incoming.context.ifEmpty { known.context },
                    recommendation = incoming.recommendation ?: known.recommendation,
                    why = incoming.why ?: known.why,
                    options = incoming.options.ifEmpty { known.options },
                    impact = incoming.impact ?: known.impact,
                )
            }
        }
        // As ligações entram depois de todas as perguntas da rodada: a ordem dos campos do JSON não importa.
        round.forEach { incoming ->
            incoming.dependsOn.forEach { target ->
                val decision = byId[incoming.id] ?: return@forEach
                if (target != incoming.id && target in byId && !dependsOn(byId, target, incoming.id)) {
                    byId[incoming.id] = decision.copy(dependsOn = (decision.dependsOn + target).distinct())
                }
            }
        }

        // conflicts leva decisão respondida para revisão, sem nunca alterar a resposta da pessoa.
        var firstConflict: String? = null
        reply.conflicts.forEach { id ->
            val d = byId[id]
            if (d != null && d.status == DecisionStatus.Decided) {
                byId[id] = d.copy(status = DecisionStatus.Review)
                if (firstConflict == null) firstConflict = id
            }
        }

        val mergedDimensions = mergeDimensions(reply.dimensions)
        val mergedAssessment = mergeAssessment(reply.assessment)
        val mergedFindings = mergeFindings(reply.findings, reply.resolved)
        val mergedBug = mergeBug(reply.bug)
        val currentCycle = cycle ?: InterviewCycle()
        val candidateNext = reply.next?.id?.takeIf { id ->
            id !in removedIds && byId[id]?.status.let { s -> s != null && s != DecisionStatus.Decided }
        }

        val nextId: String?
        val nextCycle: InterviewCycle?
        val nextExhausted: Boolean
        when {
            firstConflict != null -> {
                nextId = firstConflict
                nextCycle = cycle
                nextExhausted = false
            }
            // A última resposta da rodada ainda é avaliada, mas a pergunta nova espera a pessoa pedir outra rodada.
            candidateNext != null && currentCycle.reachedLimit -> {
                nextId = null
                nextCycle = currentCycle
                nextExhausted = false
            }
            candidateNext != null -> {
                nextId = candidateNext
                val isNewInCycle = candidateNext != currentId
                nextCycle = if (isNewInCycle) currentCycle.copy(asked = currentCycle.asked + 1) else currentCycle
                nextExhausted = false
            }
            else -> {
                nextId = null
                nextCycle = cycle
                nextExhausted = reply.done && byId.values.none { it.status == DecisionStatus.Review }
            }
        }
        return copy(
            decisions = byId.values.toList(),
            currentId = nextId,
            exhausted = nextExhausted,
            dimensions = mergedDimensions,
            cycle = nextCycle,
            assessment = mergedAssessment,
            findings = mergedFindings,
            bug = mergedBug,
            reevaluateIds = emptyList(),
        )
    }

    /**
     * Mescla investigação de bug vinda do modelo (S14):
     * - nunca sobrescreve campos já preenchidos pela pessoa, nem [approved], [before] ou [after];
     * - sem passos e observado, mantém apenas instruções de coleta e causa incerta;
     * - relato ou diagnóstico diferente do aprovado exige nova aprovação.
     */
    private fun mergeBug(incoming: BugInvestigation?): BugInvestigation? {
        if (incoming == null) return bug
        val prev = bug
        val merged = BugInvestigation(
            version = prev?.version ?: incoming.version,
            environment = prev?.environment ?: incoming.environment,
            steps = prev?.steps ?: incoming.steps,
            expected = prev?.expected ?: incoming.expected,
            observed = prev?.observed ?: incoming.observed,
            frequency = prev?.frequency ?: incoming.frequency,
            diagnosis = incoming.diagnosis ?: prev?.diagnosis,
            approved = prev?.approved ?: false,
            before = prev?.before,
            after = prev?.after,
        ).normalized()
        val unchanged = merged == prev?.normalized()
        return merged.copy(approved = merged.approved && unchanged).takeIf { !it.isEmpty() }
    }

    /**
     * Mescla achados de qualidade (S13):
     * - `quote` precisa existir literalmente no pedido ou em uma resposta (exceto em `ausencia`);
     * - achados marcados como `inaplicavel` ou `corrigido` pela pessoa nunca são reabertos pelo modelo;
     * - em reavaliação seletiva, `resolved` remove/marca como corrigido apenas os achados resolvidos.
     */
    private fun mergeFindings(incoming: List<QualityFinding>, resolved: List<String>): List<QualityFinding> {
        if (incoming.isEmpty() && resolved.isEmpty()) return findings
        val sources = buildList {
            add(goal)
            decisions.mapNotNullTo(this) { it.answer }
        }
        val byId = LinkedHashMap(findings.associateBy { it.id })
        // Reavaliação seletiva: o que não foi enviado não pode mudar, mesmo que a IA responda sobre ele.
        val inScope = { id: String -> reevaluateIds.isEmpty() || id in reevaluateIds }
        val resolvedSet = resolved.filter(inScope).toSet()
        resolvedSet.forEach { id ->
            val existing = byId[id]
            if (existing != null && existing.status == FindingStatus.Pendente) {
                byId[id] = existing.copy(status = FindingStatus.Corrigido)
            }
        }
        incoming.filter { inScope(it.id) }.forEach { item ->
            val rawQuote = item.quote?.trim()?.ifEmpty { null }
            val literalQuote = rawQuote?.takeIf { q -> sources.any { src -> src.contains(q) } }
            if (item.kind != FindingKind.Ausencia && literalQuote == null) return@forEach
            val existing = byId[item.id]
            if (existing != null && existing.status != FindingStatus.Pendente) return@forEach
            if (item.id in resolvedSet) return@forEach
            byId[item.id] = QualityFinding(
                id = item.id,
                kind = item.kind,
                domain = item.domain,
                quote = literalQuote,
                why = item.why,
                question = item.question,
                status = FindingStatus.Pendente,
                note = existing?.note,
            )
        }
        return byId.values.toList()
    }

    /** Mescla avaliação vinda do modelo: recomendação nunca vira veredito e escolha da pessoa é preservada. */
    private fun mergeAssessment(incoming: IdeaAssessment?): IdeaAssessment? {
        if (incoming == null) return assessment
        val clean = incoming.normalized()
        if (clean.isEmpty()) return assessment
        val prev = assessment
        return IdeaAssessment(
            facts = clean.facts.ifEmpty { prev?.facts.orEmpty() },
            assumptions = clean.assumptions.ifEmpty { prev?.assumptions.orEmpty() },
            gaps = clean.gaps.ifEmpty { prev?.gaps.orEmpty() },
            experiment = clean.experiment ?: prev?.experiment,
            recommendation = clean.recommendation ?: prev?.recommendation,
            verdict = prev?.verdict,
            reason = prev?.reason,
            basedOn = revision,
            specSessionId = prev?.specSessionId,
        ).normalized()
    }

    private fun mergeDimensions(incoming: List<DimensionAssessment>): List<DimensionAssessment> {
        if (incoming.isEmpty()) return dimensions
        val sources = buildList {
            add(goal)
            decisions.mapNotNullTo(this) { it.answer }
        }
        val byId = LinkedHashMap(dimensions.associateBy { it.id })
        incoming.forEach { item ->
            val quote = item.quote?.trim()?.takeIf { it.isNotEmpty() && sources.any { src -> src.contains(it) } }
            val state = if (quote == null && item.state == DimensionState.Clara) DimensionState.Parcial else item.state
            byId[item.id] = DimensionAssessment(item.id, state, quote)
        }
        return DimensionId.entries.mapNotNull { byId[it] }
    }

    /** Verdadeiro se [from] já depende de [target]: aceitar a ligação inversa criaria um ciclo. */
    private fun dependsOn(all: Map<String, Decision>, from: String, target: String): Boolean {
        val seen = HashSet<String>()
        val stack = ArrayDeque(listOf(from))
        while (stack.isNotEmpty()) {
            val id = stack.removeLast()
            if (id == target) return true
            if (seen.add(id)) stack.addAll(all[id]?.dependsOn.orEmpty())
        }
        return false
    }

    companion object {
        const val MAX_DECISIONS = 40
        const val DEFAULT_CYCLE_LIMIT = 5
    }
}

/** Contrato JSON da entrevista, gravado dentro da sessão e compartilhado com o desktop. */
object InterviewCodec {
    fun encode(interview: Interview): JsonObject = buildJsonObject {
        put("schema", INTERVIEW_SCHEMA_VERSION)
        put("skill", encodeSkill(interview.skill))
        put("status", interview.status.name.lowercase())
        put("goal", interview.goal)
        put("currentId", interview.currentId)
        put("exhausted", interview.exhausted)
        put("revision", interview.revision)
        if (interview.scriptRevision > 0) put("scriptRevision", interview.scriptRevision)
        interview.proposal?.let { p ->
            put(
                "proposal",
                buildJsonObject {
                    put("messageId", p.messageId)
                    put("skillId", p.skillId)
                    put("basedOn", p.basedOn)
                    put("edited", p.edited)
                },
            )
        }
        if (interview.dimensions.isNotEmpty()) {
            put(
                "dimensions",
                buildJsonArray {
                    interview.dimensions.forEach { dim ->
                        add(
                            buildJsonObject {
                                put("id", dim.id.wire)
                                put("state", dim.state.wire)
                                dim.quote?.let { put("quote", it) }
                            },
                        )
                    }
                },
            )
        }
        interview.cycle?.let { c ->
            put(
                "cycle",
                buildJsonObject {
                    put("asked", c.asked)
                    put("limit", c.limit)
                },
            )
        }
        interview.assessment?.normalized()?.takeIf { !it.isEmpty() }?.let { a ->
            put(
                "assessment",
                buildJsonObject {
                    put(
                        "facts",
                        buildJsonArray {
                            a.facts.forEach { f ->
                                add(
                                    buildJsonObject {
                                        put("text", f.text)
                                        put("source", f.source)
                                    },
                                )
                            }
                        },
                    )
                    put("assumptions", buildJsonArray { a.assumptions.forEach { add(it) } })
                    put("gaps", buildJsonArray { a.gaps.forEach { add(it) } })
                    a.experiment?.let { e ->
                        put(
                            "experiment",
                            buildJsonObject {
                                put("action", e.action)
                                put("abandon", e.abandon)
                            },
                        )
                    }
                    a.recommendation?.let { put("recommendation", it.wire) }
                    a.verdict?.let { put("verdict", it.wire) }
                    a.reason?.let { put("reason", it) }
                    put("basedOn", a.basedOn)
                    a.specSessionId?.let { put("specSessionId", it) }
                },
            )
        }
        if (interview.findings.isNotEmpty()) {
            put(
                "findings",
                buildJsonArray {
                    interview.findings.forEach { f ->
                        add(
                            buildJsonObject {
                                put("id", f.id)
                                put("kind", f.kind.wire)
                                put("domain", f.domain)
                                f.quote?.let { put("quote", it) }
                                put("why", f.why)
                                put("question", f.question)
                                put("status", f.status.wire)
                                f.note?.let { put("note", it) }
                            },
                        )
                    }
                },
            )
        }
        interview.bug?.normalized()?.takeIf { !it.isEmpty() }?.let { b ->
            put(
                "bug",
                buildJsonObject {
                    b.version?.let { put("version", it) }
                    b.environment?.let { put("environment", it) }
                    b.steps?.let { put("steps", it) }
                    b.expected?.let { put("expected", it) }
                    b.observed?.let { put("observed", it) }
                    b.frequency?.let { put("frequency", it) }
                    b.diagnosis?.let { d ->
                        put(
                            "diagnosis",
                            buildJsonObject {
                                put("evidence", buildJsonArray { d.evidence.forEach { add(it) } })
                                d.hypothesis?.let { put("hypothesis", it) }
                                d.rival?.let { put("rival", it) }
                                put("certain", d.certain)
                                put("collect", buildJsonArray { d.collect.forEach { add(it) } })
                            },
                        )
                    }
                    put("approved", b.approved)
                    b.before?.let { p ->
                        put(
                            "before",
                            buildJsonObject {
                                put("config", p.config)
                                put("result", p.result)
                            },
                        )
                    }
                    b.after?.let { p ->
                        put(
                            "after",
                            buildJsonObject {
                                put("config", p.config)
                                put("result", p.result)
                            },
                        )
                    }
                },
            )
        }
        put("decisions", buildJsonArray { interview.decisions.forEach { add(encodeDecision(it)) } })
    }

    private fun encodeDecision(d: Decision) = buildJsonObject {
        put("id", d.id)
        put("question", d.question)
        put("context", d.context)
        put("recommendation", d.recommendation)
        put("why", d.why)
        put("options", buildJsonArray { d.options.forEach { add(it.title) } })
        put("optionDetails", buildJsonArray { d.options.forEach { add(it.detail) } })
        put("answer", d.answer)
        put("reason", d.reason)
        put("status", d.status.name.lowercase())
        put("skipped", d.skipped)
        put("revision", d.revision)
        put("dependsOn", buildJsonArray { d.dependsOn.forEach { add(it) } })
        put("skillId", d.skillId)
        d.impact?.let { put("impact", it) }
    }

    fun decode(root: JsonObject): Decoded<Interview> = versioned(root, INTERVIEW_SCHEMA_VERSION) { obj ->
        val decisions = (obj.getValue("decisions") as JsonArray).map { decodeDecision(it as JsonObject) }
        val ids = decisions.map { it.id }.toSet()
        require(ids.size == decisions.size) { "decisão repetida" }
        val dimensions = (obj["dimensions"] as? JsonArray).orEmpty().mapNotNull { item ->
            val d = item as? JsonObject ?: return@mapNotNull null
            val id = d.strOrNull("id")?.let(DimensionId::fromWire) ?: return@mapNotNull null
            val state = d.strOrNull("state")?.let(DimensionState::fromWire) ?: return@mapNotNull null
            DimensionAssessment(id, state, d.strOrNull("quote")?.ifEmpty { null })
        }
        val cycle = (obj["cycle"] as? JsonObject)?.let { c ->
            InterviewCycle(
                asked = c.long("asked").toInt().coerceAtLeast(0),
                limit = c.long("limit").toInt().coerceAtLeast(1),
            )
        }
        val assessment = (obj["assessment"] as? JsonObject)?.let { a ->
            val facts = (a["facts"] as? JsonArray).orEmpty().mapNotNull { item ->
                val f = item as? JsonObject ?: return@mapNotNull null
                val text = f.strOrNull("text")?.trim().orEmpty()
                if (text.isEmpty()) return@mapNotNull null
                AssessmentFact(text, f.strOrNull("source")?.trim().orEmpty())
            }
            val experiment = (a["experiment"] as? JsonObject)?.let { e ->
                AssessmentExperiment(
                    action = e.strOrNull("action")?.trim().orEmpty(),
                    abandon = e.strOrNull("abandon")?.trim().orEmpty(),
                )
            }
            IdeaAssessment(
                facts = facts,
                assumptions = a.strings("assumptions"),
                gaps = a.strings("gaps"),
                experiment = experiment,
                recommendation = a.strOrNull("recommendation")?.let(AssessmentVerdict::fromWire),
                verdict = a.strOrNull("verdict")?.let(AssessmentVerdict::fromWire),
                reason = a.strOrNull("reason"),
                basedOn = if ("basedOn" in a) a.long("basedOn").toInt().coerceAtLeast(0) else 0,
                specSessionId = a.strOrNull("specSessionId"),
            ).normalized().takeIf { !it.isEmpty() }
        }
        val findings = (obj["findings"] as? JsonArray).orEmpty().mapNotNull { item ->
            val f = item as? JsonObject ?: return@mapNotNull null
            val id = f.strOrNull("id")?.trim()?.ifEmpty { null } ?: return@mapNotNull null
            val kind = f.strOrNull("kind")?.let(FindingKind::fromWire) ?: return@mapNotNull null
            val domain = f.strOrNull("domain")?.trim().orEmpty()
            val why = f.strOrNull("why")?.trim().orEmpty()
            val question = f.strOrNull("question")?.trim().orEmpty()
            if (why.isEmpty() && question.isEmpty()) return@mapNotNull null
            val rawStatus = f.strOrNull("status")?.let(FindingStatus::fromWire) ?: FindingStatus.Pendente
            val note = f.strOrNull("note")?.trim()?.ifEmpty { null }
            val status = if (rawStatus == FindingStatus.Inaplicavel && note == null) FindingStatus.Pendente else rawStatus
            QualityFinding(
                id = id,
                kind = kind,
                domain = domain,
                quote = f.strOrNull("quote")?.trim()?.ifEmpty { null },
                why = why,
                question = question,
                status = status,
                note = note,
            )
        }.distinctBy { it.id }
        val bug = (obj["bug"] as? JsonObject)?.let { b ->
            val diagnosis = (b["diagnosis"] as? JsonObject)?.let { d ->
                BugDiagnosis(
                    evidence = d.strings("evidence"),
                    hypothesis = d.strOrNull("hypothesis"),
                    rival = d.strOrNull("rival"),
                    certain = d.flag("certain"),
                    collect = d.strings("collect"),
                )
            }
            val before = (b["before"] as? JsonObject)?.let { p ->
                RegressionProof(p.strOrNull("config").orEmpty(), p.strOrNull("result").orEmpty())
            }
            val after = (b["after"] as? JsonObject)?.let { p ->
                RegressionProof(p.strOrNull("config").orEmpty(), p.strOrNull("result").orEmpty())
            }
            BugInvestigation(
                version = b.strOrNull("version"),
                environment = b.strOrNull("environment"),
                steps = b.strOrNull("steps"),
                expected = b.strOrNull("expected"),
                observed = b.strOrNull("observed"),
                frequency = b.strOrNull("frequency"),
                diagnosis = diagnosis,
                approved = b.flag("approved"),
                before = before,
                after = after,
            ).normalized().takeIf { !it.isEmpty() }
        }
        Interview(
            skill = decodeSkill(obj.getValue("skill") as JsonObject),
            goal = obj.str("goal"),
            status = InterviewStatus.entries.first { it.name.lowercase() == obj.str("status") },
            decisions = decisions.map { d -> d.copy(dependsOn = d.dependsOn.filter(ids::contains)) },
            currentId = obj.strOrNull("currentId")?.takeIf(ids::contains),
            exhausted = obj.flag("exhausted"),
            revision = if ("revision" in obj) obj.long("revision").toInt() else decisions.sumOf { it.revision },
            scriptRevision = if ("scriptRevision" in obj) obj.long("scriptRevision").toInt().coerceAtLeast(0) else 0,
            proposal = (obj["proposal"] as? JsonObject)?.let { p ->
                Proposal(p.str("messageId"), p.str("skillId"), p.long("basedOn").toInt(), p.strOrNull("edited"))
            },
            dimensions = dimensions,
            cycle = cycle,
            assessment = assessment,
            findings = findings,
            bug = bug,
        )
    }

    private fun decodeDecision(obj: JsonObject): Decision {
        val details = obj.strings("optionDetails")
        return Decision(
            id = obj.str("id"),
            question = obj.str("question"),
            context = obj.strOrNull("context").orEmpty(),
            recommendation = obj.strOrNull("recommendation"),
            why = obj.strOrNull("why"),
            options = obj.strings("options").mapIndexed { i, title -> DecisionOption(title, details.getOrNull(i).orEmpty()) },
            answer = obj.strOrNull("answer"),
            reason = obj.strOrNull("reason"),
            status = DecisionStatus.entries.first { it.name.lowercase() == obj.str("status") },
            skipped = obj.flag("skipped"),
            revision = obj.long("revision").toInt(),
            dependsOn = obj.strings("dependsOn"),
            skillId = obj.strOrNull("skillId"),
            impact = (obj["impact"] as? JsonPrimitive)?.longOrNull?.toInt()?.takeIf { it in 1..3 },
        )
    }

    fun encodeSkill(ref: SkillRef): JsonObject = buildJsonObject {
        put("id", ref.id)
        put("version", ref.version)
        ref.digest?.let { put("digest", it) }
    }

    fun decodeSkill(obj: JsonObject) = SkillRef(
        id = obj.str("id"),
        version = obj.long("version").toInt(),
        digest = obj.strOrNull("digest")?.ifEmpty { null },
    )
}

internal fun JsonObject.strings(key: String): List<String> = (this[key] as? JsonArray).orEmpty().mapNotNull { (it as? JsonPrimitive)?.contentOrNull }
