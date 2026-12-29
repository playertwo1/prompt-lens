package io.github.playertwo1.promptlens.skills

import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.SendOutcome
import io.github.playertwo1.promptlens.agent.SessionSkills
import io.github.playertwo1.promptlens.agent.SessionStore
import io.github.playertwo1.promptlens.core.Rule
import java.util.UUID

/** Aplica o roteiro da skill aos envios e lê as respostas. Sem estado próprio: tudo fica na conversa. */
class SkillRuntime(
    private val catalog: SkillCatalog,
    private val mask: (String) -> String,
    private val rules: () -> List<Rule> = { emptyList() },
    private val sections: SkillSectionStore? = null,
    private val newMark: () -> String = { UUID.randomUUID().toString().take(8) },
) : SessionSkills {
    override fun refusal(session: ChatSession): SendOutcome? {
        val skill = session.skill ?: return null
        val interview = session.interview
        return when (catalog.resolve(skill, session.skillPinned)) {
            SkillResolution.Unavailable -> SendOutcome.SkillUnavailable
            is SkillResolution.Changed, is SkillResolution.UnknownVersion -> SendOutcome.SkillVersionChanged
            is SkillResolution.Matched -> when {
                interview != null && interview.decisions.any { it.status == DecisionStatus.Review } -> SendOutcome.ReviewPending
                else -> null
            }
        }
    }

    override fun resolvePrompt(session: ChatSession): ResolvedPrompt {
        val sectionOverride = session.skill?.id?.let { skillId ->
            sections?.findForSession(
                sessionId = session.id,
                isPrivate = session.isPrivate,
                base = skillId,
                anchor = SkillSections.ALLOWED_ANCHOR,
                projectId = session.projectId,
            )
        }
        return InstructionResolver.resolveConversation(
            skillRef = session.skill,
            skillPinned = session.skillPinned,
            interview = session.interview,
            catalog = catalog,
            rules = rules(),
            projectId = session.projectId,
            projectName = session.projectName,
            mask = mask,
            newMark = newMark,
            sectionOverride = sectionOverride,
        )
    }

    override fun system(session: ChatSession): String? = resolvePrompt(session).system

    override fun onReply(session: ChatSession): ChatSession {
        val skill = session.skill?.let { catalog.usable(it, session.skillPinned) } ?: return session
        val reply = session.messages.last { it.role == AgentRole.Assistant }
        val interview = session.interview
        val next = when {
            interview == null -> null
            skill.asksQuestions -> SkillProtocol.parseReply(reply.text)
                // O registro vai para o disco, para o próximo pedido e para a exportação.
                ?.mapText(mask)?.let(interview::merge) ?: interview
            skill.writesDocument -> interview.copy(proposal = Proposal(reply.id, skill.id, interview.revision))
            else -> interview
        }
        return session.copy(
            interview = next,
            skill = if (session.skillOnce) null else session.skill,
            skillOnce = false,
            skillPinned = if (session.skillOnce) false else session.skillPinned,
        )
    }
}

/**
 * Ações da pessoa em uma conversa com skill. Toda resposta é gravada antes do pedido seguinte: sem conta, sem
 * rede ou com o app fechado no meio, a decisão continua lá e [askNext] retoma. Nada é enviado sozinho.
 */
class SkillSessions(
    private val store: SessionStore,
    val catalog: SkillCatalog,
    val sections: SkillSectionStore = SkillSectionStore.inMemory(),
) {
    private fun session(id: String): ChatSession? = store.sessions.value.firstOrNull { it.id == id }

    /** Só a skill Planejar em uma conversa com identificador de projeto (nunca nome) aceita personalização (S16). */
    fun canCustomizeSection(session: ChatSession): Boolean = session.skill?.id == SkillSections.ALLOWED_BASE && !session.projectId.isNullOrBlank()

    /** Personalização guardada para a sessão atual, se existir. */
    fun sectionOverrideFor(session: ChatSession): SkillSectionOverride? {
        if (!canCustomizeSection(session)) return null
        return sections.findForSession(
            sessionId = session.id,
            isPrivate = session.isPrivate,
            base = SkillSections.ALLOWED_BASE,
            anchor = SkillSections.ALLOWED_ANCHOR,
            projectId = session.projectId,
        )
    }

    /** Estado resolvido da personalização da sessão frente ao roteiro base atual (S16). */
    fun sectionStatusFor(session: ChatSession): SectionApplyResult? {
        if (!canCustomizeSection(session)) return null
        val base = catalog.find(SkillSections.ALLOWED_BASE) ?: return null
        return SkillSections.apply(
            baseId = base.id,
            baseInstructions = base.instructions,
            projectId = session.projectId,
            override = sectionOverrideFor(session),
        )
    }

    /** Prévia ao vivo da seção personalizada pela mesma regra pura usada no envio. */
    fun previewSection(session: ChatSession, replacement: String): SectionPreviewResult? {
        if (!canCustomizeSection(session)) return null
        val base = catalog.find(SkillSections.ALLOWED_BASE) ?: return null
        return SkillSections.preview(base, session.projectId, replacement, SkillSections.ALLOWED_ANCHOR)
    }

    /** Salva a personalização da seção de saída para o projeto da conversa (ou só em memória se privada). */
    suspend fun saveSectionOverride(session: ChatSession, replacement: String): SectionSaveOutcome {
        val base = catalog.find(SkillSections.ALLOWED_BASE)
            ?: return SectionSaveOutcome.Rejected(SectionRejection.UnauthorizedTarget)
        return sections.saveForSession(
            sessionId = session.id,
            isPrivate = session.isPrivate,
            baseSkill = base,
            anchor = SkillSections.ALLOWED_ANCHOR,
            projectId = session.projectId,
            replacement = replacement,
        )
    }

    /** Descarta a personalização e restaura a seção original do roteiro (ou só na sessão se privada). */
    suspend fun restoreSectionOriginal(session: ChatSession): SectionSaveOutcome = sections.removeForSession(
        sessionId = session.id,
        isPrivate = session.isPrivate,
        base = SkillSections.ALLOWED_BASE,
        anchor = SkillSections.ALLOWED_ANCHOR,
        projectId = session.projectId,
    )

    /**
     * Começa ou troca a skill de entrevista ou de documento. Em uma conversa que já tem decisões, elas seguem
     * para a nova skill. [turn] é o texto que aparece como fala da pessoa.
     */
    fun start(sessionId: String, skillId: String, goal: String, turn: String): SendOutcome {
        val current = session(sessionId) ?: return SendOutcome.SessionMissing
        val skill = catalog.find(skillId)?.takeIf { it.compatible } ?: return SendOutcome.SkillUnavailable
        if (current.interview == null && goal.isBlank()) return SendOutcome.EmptyText
        val masked = store.maskedPreview(goal) ?: return SendOutcome.RedactionFailed
        val preparedGoal = SkillTextCondenser.condenseForBudget(masked, SkillTextCondenser.SAFE_MODEL_CHARS)
        val preparedTurn = SkillTextCondenser.condenseForBudget(
            turn.ifBlank { preparedGoal },
            SkillTextCondenser.SAFE_MODEL_CHARS,
        )
        if (!store.isUsable(current.account)) return SendOutcome.AccountUnavailable
        if (store.isModelRetired(current.account, current.modelId)) return SendOutcome.ModelRetired
        val changed = store.updateInterview(sessionId) { old ->
            old?.copy(skill = skill.ref, status = InterviewStatus.Active, currentId = null, exhausted = false, cycle = null)
                ?: Interview(skill = skill.ref, goal = preparedGoal)
        } &&
            store.setSkill(sessionId, skill.ref)
        if (!changed) return SendOutcome.Busy
        return advance(sessionId, preparedTurn)
    }

    /** Usa uma skill de orientação na conversa: só na próxima resposta ou até ser removida. */
    fun guide(sessionId: String, skillId: String, once: Boolean): Boolean {
        val skill = catalog.find(skillId)?.takeIf { it.compatible } ?: return false
        return store.setSkill(sessionId, skill.ref, once)
    }

    /** Remove uma skill de orientação. */
    fun stopGuiding(sessionId: String): Boolean = store.setSkill(sessionId, null)

    /** Volta à conversa comum. As decisões ficam guardadas e podem ser retomadas. */
    fun leave(sessionId: String): Boolean = store.updateInterview(sessionId) { it?.copy(status = InterviewStatus.Paused) } && store.setSkill(sessionId, null)

    fun pause(sessionId: String): Boolean = store.updateInterview(sessionId) { it?.copy(status = InterviewStatus.Paused) }

    fun resume(sessionId: String): Boolean {
        val current = session(sessionId) ?: return false
        val interview = current.interview ?: return false
        return store.updateInterview(sessionId) { it?.copy(status = InterviewStatus.Active) } &&
            store.setSkill(sessionId, interview.skill, pinned = current.skillPinned)
    }

    /** Fixa a versão anterior da skill (S8) quando o digest bate com [SkillCatalog.findPrevious]. Nada é enviado. */
    fun keepPreviousSkill(sessionId: String): Boolean {
        val current = session(sessionId) ?: return false
        val ref = current.skill ?: return false
        val resolution = catalog.resolve(ref, pinned = false)
        if (resolution !is SkillResolution.Changed || resolution.previous == null) return false
        return store.setSkill(sessionId, ref, once = current.skillOnce, pinned = true)
    }

    /**
     * Adota a versão atual do catálogo (S8), somando 1 na revisão do roteiro sem mexer na revisão das respostas.
     * Nada é enviado automaticamente.
     */
    fun useCurrentSkill(sessionId: String): Boolean {
        val current = session(sessionId) ?: return false
        val ref = current.skill ?: return false
        val target = when (val res = catalog.resolve(ref, pinned = false)) {
            is SkillResolution.Changed -> res.current
            is SkillResolution.UnknownVersion -> res.current
            else -> return false
        }
        // Só o roteiro da própria entrevista muda: outra skill usada na conversa não o substitui.
        val interviewOk = if (current.interview?.skill?.id == target.id) {
            store.updateInterview(sessionId) { it?.useSkill(target.ref) }
        } else {
            true
        }
        return interviewOk && store.setSkill(sessionId, target.ref, once = current.skillOnce, pinned = false)
    }

    /** Grava a resposta. Com [askNext] falso não consulta a IA: a pessoa vai levar a decisão para outra skill. */
    fun answer(
        sessionId: String,
        decisionId: String,
        answer: String,
        reason: String? = null,
        askNext: Boolean = true,
    ): SendOutcome {
        val decision = session(sessionId)?.interview?.decisions?.firstOrNull { it.id == decisionId }
            ?: return SendOutcome.SessionMissing
        if (answer.isBlank()) return SendOutcome.EmptyText
        val text = store.maskedPreview(answer) ?: return SendOutcome.RedactionFailed
        val why = reason?.takeIf { it.isNotBlank() }?.let { store.maskedPreview(it) ?: return SendOutcome.RedactionFailed }
        if (!store.updateInterview(sessionId) { it?.answer(decisionId, text, why) }) return SendOutcome.Busy
        if (showReview(sessionId) || !askNext) return SendOutcome.LocalOnly
        return advance(sessionId, listOfNotNull(decision.question, text, why).joinToString("\n"))
    }

    fun skip(sessionId: String, decisionId: String, label: String): SendOutcome {
        val decision = session(sessionId)?.interview?.decisions?.firstOrNull { it.id == decisionId }
            ?: return SendOutcome.SessionMissing
        if (!store.updateInterview(sessionId) { it?.skip(decisionId) }) return SendOutcome.Busy
        return advance(sessionId, decision.question + "\n" + label)
    }

    /** Inicia uma nova rodada de perguntas por toque explícito (S12) após atingir o limite do ciclo. */
    fun newRound(sessionId: String, turn: String): SendOutcome {
        if (session(sessionId)?.interview == null) return SendOutcome.SessionMissing
        if (!store.updateInterview(sessionId) { it?.startNewRound() }) return SendOutcome.Busy
        return advance(sessionId, turn)
    }

    /**
     * Registra o parecer escolhido pela pessoa na avaliação de ideia (S11).
     * Operação estritamente local: nunca envia nada sozinha nem cria plano/tarefas.
     */
    fun recordAssessmentVerdict(
        sessionId: String,
        verdict: AssessmentVerdict?,
        reason: String? = null,
    ): SendOutcome {
        if (session(sessionId)?.interview == null) return SendOutcome.SessionMissing
        val maskedReason = reason?.takeIf { it.isNotBlank() }?.let {
            store.maskedPreview(it) ?: return SendOutcome.RedactionFailed
        }
        return if (store.updateInterview(sessionId) { it?.recordVerdict(verdict, maskedReason) }) {
            SendOutcome.LocalOnly
        } else {
            SendOutcome.Busy
        }
    }

    /**
     * Abre a especificação (Planejar) manualmente quando o veredito da pessoa é [AssessmentVerdict.Avancar].
     * Chamar duas vezes reabre a mesma especificação ([IdeaAssessment.specSessionId]) sem criar outra.
     * Nunca envia nada automaticamente nem inicia execução.
     */
    fun openSpecificationFromAssessment(sessionId: String): String? {
        val current = session(sessionId) ?: return null
        val interview = current.interview ?: return null
        val assessment = interview.assessment ?: return null
        if (assessment.verdict != AssessmentVerdict.Avancar) return null
        val existingId = assessment.specSessionId
        if (existingId != null && store.sessions.value.any { it.id == existingId }) {
            store.select(existingId)
            return existingId
        }
        val planSkill = catalog.find(BuiltInSkills.PLAN)?.takeIf { it.compatible } ?: return null
        val specId = store.createSession(
            account = current.account,
            modelId = current.modelId,
            modelName = current.modelName,
            projectId = current.projectId,
            projectName = current.projectName,
            isPrivate = current.isPrivate,
        ) ?: return null
        val specInterview = Interview(
            skill = planSkill.ref,
            goal = interview.goal,
            status = InterviewStatus.Active,
            decisions = interview.decisions,
            revision = interview.revision,
            assessment = assessment.copy(specSessionId = specId),
        )
        val initialized = store.updateInterview(specId) { specInterview } && store.setSkill(specId, planSkill.ref)
        if (!initialized) {
            store.deleteSession(specId)
            return null
        }
        store.updateInterview(sessionId) { it?.linkSpecSession(specId) }
        store.select(specId)
        return specId
    }

    /**
     * Aplica correção de um achado de qualidade (S13) depois de a pessoa revisar a diferença.
     * Operação local: nunca envia nada sozinha.
     */
    fun fixFinding(
        sessionId: String,
        findingId: String,
        updatedGoal: String,
        note: String? = null,
    ): SendOutcome {
        if (session(sessionId)?.interview == null) return SendOutcome.SessionMissing
        if (updatedGoal.isBlank()) return SendOutcome.EmptyText
        val maskedGoal = store.maskedPreview(updatedGoal) ?: return SendOutcome.RedactionFailed
        val preparedGoal = SkillTextCondenser.condenseForBudget(maskedGoal, SkillTextCondenser.SAFE_MODEL_CHARS)
        val maskedNote = note?.takeIf { it.isNotBlank() }?.let {
            store.maskedPreview(it) ?: return SendOutcome.RedactionFailed
        }
        return if (store.updateInterview(sessionId) { it?.fixFinding(findingId, preparedGoal, maskedNote) }) {
            SendOutcome.LocalOnly
        } else {
            SendOutcome.Busy
        }
    }

    /** Marca um achado de qualidade como inaplicável (S13). Exige motivo obrigatório. */
    fun markFindingInapplicable(sessionId: String, findingId: String, note: String): SendOutcome {
        if (session(sessionId)?.interview == null) return SendOutcome.SessionMissing
        if (note.isBlank()) return SendOutcome.EmptyText
        val maskedNote = store.maskedPreview(note) ?: return SendOutcome.RedactionFailed
        var updated = false
        val ok = store.updateInterview(sessionId) { old ->
            val next = old?.markFindingInapplicable(findingId, maskedNote)
            if (next != null) {
                updated = true
                next
            } else {
                old
            }
        }
        return when {
            !ok -> SendOutcome.Busy
            !updated -> SendOutcome.SessionMissing
            else -> SendOutcome.LocalOnly
        }
    }

    /** Mantém um achado explicitamente pendente (S13). */
    fun keepFindingPending(sessionId: String, findingId: String): SendOutcome {
        if (session(sessionId)?.interview == null) return SendOutcome.SessionMissing
        return if (store.updateInterview(sessionId) { it?.keepFindingPending(findingId) }) {
            SendOutcome.LocalOnly
        } else {
            SendOutcome.Busy
        }
    }

    /**
     * Reavalia apenas os achados afetados (S13).
     * Se não houver nenhum achado afetado, não envia nada à IA.
     */
    fun reevaluateFindings(
        sessionId: String,
        findingIds: List<String>,
        turn: String,
    ): SendOutcome {
        val interview = session(sessionId)?.interview ?: return SendOutcome.SessionMissing
        val affected = interview.affectedFindings(findingIds.ifEmpty { null })
        if (affected.isEmpty()) return SendOutcome.LocalOnly
        val ids = affected.map { it.id }
        if (!store.updateInterview(sessionId) { it?.prepareReevaluation(ids) }) return SendOutcome.Busy
        val targetedTurn = buildString {
            append(turn.trim().ifEmpty { "Reavaliar achados" })
            append("\nAchados: ").append(ids.joinToString(", "))
        }
        return advance(sessionId, targetedTurn)
    }

    /** Atualiza os campos do relato de bug informados pela pessoa, aplicando máscara antes do disco (S14). */
    fun updateBugReport(
        sessionId: String,
        version: String? = null,
        environment: String? = null,
        steps: String? = null,
        expected: String? = null,
        observed: String? = null,
        frequency: String? = null,
    ): SendOutcome {
        if (session(sessionId)?.interview == null) return SendOutcome.SessionMissing
        fun maskOrNull(value: String?): String? = value?.takeIf { it.isNotBlank() }?.let { store.maskedPreview(it) }
        val mVersion = if (version != null && version.isNotBlank()) maskOrNull(version) ?: return SendOutcome.RedactionFailed else null
        val mEnv = if (environment != null && environment.isNotBlank()) maskOrNull(environment) ?: return SendOutcome.RedactionFailed else null
        val mSteps = if (steps != null && steps.isNotBlank()) maskOrNull(steps) ?: return SendOutcome.RedactionFailed else null
        val mExpected = if (expected != null && expected.isNotBlank()) maskOrNull(expected) ?: return SendOutcome.RedactionFailed else null
        val mObserved = if (observed != null && observed.isNotBlank()) maskOrNull(observed) ?: return SendOutcome.RedactionFailed else null
        val mFreq = if (frequency != null && frequency.isNotBlank()) maskOrNull(frequency) ?: return SendOutcome.RedactionFailed else null
        return if (
            store.updateInterview(sessionId) {
                it?.updateBugReport(mVersion, mEnv, mSteps, mExpected, mObserved, mFreq)
            }
        ) {
            SendOutcome.LocalOnly
        } else {
            SendOutcome.Busy
        }
    }

    /** Aprova ou recusa o diagnóstico de bug (S14). Recusar encerra localmente sem despacho. */
    fun approveBugDiagnosis(sessionId: String, approved: Boolean): SendOutcome {
        val current = session(sessionId)?.interview ?: return SendOutcome.SessionMissing
        val bug = current.bug ?: return SendOutcome.SessionMissing
        if (approved && !bug.normalized().canApprove) return SendOutcome.EmptyText
        return if (store.updateInterview(sessionId) { it?.approveBugDiagnosis(approved) }) {
            SendOutcome.LocalOnly
        } else {
            SendOutcome.Busy
        }
    }

    /** Registra prova antes/depois (S14), aplicando máscara antes do disco. Nada é executado pelo app. */
    fun recordBugProof(
        sessionId: String,
        before: RegressionProof? = null,
        after: RegressionProof? = null,
    ): SendOutcome {
        val current = session(sessionId)?.interview ?: return SendOutcome.SessionMissing
        fun maskProof(p: RegressionProof?): RegressionProof? {
            if (p == null) return null
            val c = store.maskedPreview(p.config) ?: return null
            val r = store.maskedPreview(p.result) ?: return null
            return RegressionProof(c, r)
        }
        val mBefore = if (before != null) maskProof(before) ?: return SendOutcome.RedactionFailed else current.bug?.before
        val mAfter = if (after != null) maskProof(after) ?: return SendOutcome.RedactionFailed else current.bug?.after
        return if (store.updateInterview(sessionId) { it?.recordBugProof(mBefore, mAfter) }) {
            SendOutcome.LocalOnly
        } else {
            SendOutcome.Busy
        }
    }

    /** Gera o prompt de correção limitado ao caso e à regressão, somente após aprovação explícita (S14). */
    fun bugFixPrompt(sessionId: String): String? = session(sessionId)?.interview?.bugFixPrompt()

    fun revisit(sessionId: String, decisionId: String): Boolean = store.updateInterview(sessionId) { it?.revisit(decisionId) }

    /** Pede a próxima pergunta. Toque explícito, depois de uma falha ou de uma retomada. */
    fun askNext(sessionId: String, turn: String): SendOutcome = advance(sessionId, turn)

    /** O que ficou em revisão volta à tela antes de qualquer novo pedido à IA. */
    private fun advance(sessionId: String, turn: String): SendOutcome {
        if (session(sessionId)?.interview == null) return SendOutcome.SessionMissing
        return if (showReview(sessionId)) SendOutcome.LocalOnly else store.send(sessionId, turn)
    }

    private fun showReview(sessionId: String): Boolean {
        val review = session(sessionId)?.interview?.decisions?.firstOrNull { it.status == DecisionStatus.Review } ?: return false
        return store.updateInterview(sessionId) { it?.revisit(review.id) }
    }

    /** [messageId] é a proposta que estava na tela: uma edição atrasada não cai sobre a versão nova. */
    fun editProposal(sessionId: String, messageId: String, text: String): Boolean = store.updateInterview(sessionId) { interview ->
        val proposal = interview?.proposal?.takeIf { it.messageId == messageId } ?: return@updateInterview interview
        interview.copy(proposal = proposal.copy(edited = store.maskedPreview(text) ?: return@updateInterview interview))
    }

    /** Documento pronto para usar: a edição da pessoa vence; pontos em aberto nunca somem do texto da IA. */
    fun proposalText(session: ChatSession, openHeading: String): String? {
        val interview = session.interview ?: return null
        val proposal = interview.proposal ?: return null
        proposal.edited?.let { return it }
        val text = session.messages.firstOrNull { it.id == proposal.messageId }?.text ?: return null
        return SkillProtocol.withOpenItems(text, interview, openHeading)
    }

    /** Documento final garantidamente estruturado em Markdown (`.md`) pronto para exportação/uso. */
    fun proposalMarkdown(session: ChatSession, openHeading: String, fallbackTitle: String = ""): String? {
        val text = proposalText(session, openHeading) ?: return null
        val title = session.title.ifBlank { fallbackTitle }.ifBlank { "Documento" }
        return SkillTextCondenser.ensureStructuredMarkdown(text, title)
    }
}
