package io.github.playertwo1.promptlens.skills

import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.SendOutcome
import io.github.playertwo1.promptlens.agent.SessionSkills
import io.github.playertwo1.promptlens.agent.SessionStore
import java.util.UUID

/** Aplica o roteiro da skill aos envios e lê as respostas. Sem estado próprio: tudo fica na conversa. */
class SkillRuntime(
    private val catalog: SkillCatalog,
    private val mask: (String) -> String,
    private val newMark: () -> String = { UUID.randomUUID().toString().take(8) },
) : SessionSkills {
    override fun refusal(session: ChatSession): SendOutcome? {
        val skill = session.skill ?: return null
        val interview = session.interview
        return when {
            catalog.usable(skill) == null -> SendOutcome.SkillUnavailable
            interview != null && interview.decisions.any { it.status == DecisionStatus.Review } -> SendOutcome.ReviewPending
            else -> null
        }
    }

    override fun system(session: ChatSession): String? {
        val skill = session.skill?.let(catalog::usable) ?: return null
        val script = if (skill.origin == SkillOrigin.Imported) skill.copy(instructions = mask(skill.instructions)) else skill
        return SkillProtocol.systemPrompt(script, session.interview, newMark())
    }

    override fun onReply(session: ChatSession): ChatSession {
        val skill = session.skill?.let(catalog::usable) ?: return session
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
        )
    }
}

/**
 * Ações da pessoa em uma conversa com skill. Toda resposta é gravada antes do pedido seguinte: sem conta, sem
 * rede ou com o app fechado no meio, a decisão continua lá e [askNext] retoma. Nada é enviado sozinho.
 */
class SkillSessions(private val store: SessionStore, val catalog: SkillCatalog) {
    private fun session(id: String): ChatSession? = store.sessions.value.firstOrNull { it.id == id }

    /**
     * Começa ou troca a skill de entrevista ou de documento. Em uma conversa que já tem decisões, elas seguem
     * para a nova skill. [turn] é o texto que aparece como fala da pessoa.
     */
    fun start(sessionId: String, skillId: String, goal: String, turn: String): SendOutcome {
        val current = session(sessionId) ?: return SendOutcome.SessionMissing
        val skill = catalog.find(skillId)?.takeIf { it.compatible } ?: return SendOutcome.SkillUnavailable
        if (current.interview == null && goal.isBlank()) return SendOutcome.EmptyText
        val masked = store.maskedPreview(goal) ?: return SendOutcome.RedactionFailed
        if (masked.length > SessionStore.MAX_USER_CHARS) return SendOutcome.TooLarge
        if (!store.isUsable(current.account)) return SendOutcome.AccountUnavailable
        if (store.isModelRetired(current.account, current.modelId)) return SendOutcome.ModelRetired
        val changed = store.updateInterview(sessionId) { old ->
            old?.copy(skill = skill.ref, status = InterviewStatus.Active, currentId = null, exhausted = false)
                ?: Interview(skill = skill.ref, goal = masked)
        } && store.setSkill(sessionId, skill.ref)
        if (!changed) return SendOutcome.Busy
        return advance(sessionId, turn.ifBlank { goal })
    }

    /** Usa uma skill de orientação na conversa: só na próxima resposta ou até ser removida. */
    fun guide(sessionId: String, skillId: String, once: Boolean): Boolean {
        val skill = catalog.find(skillId)?.takeIf { it.compatible } ?: return false
        return store.setSkill(sessionId, skill.ref, once)
    }

    /** Remove uma skill de orientação. */
    fun stopGuiding(sessionId: String): Boolean = store.setSkill(sessionId, null)

    /** Volta à conversa comum. As decisões ficam guardadas e podem ser retomadas. */
    fun leave(sessionId: String): Boolean =
        store.updateInterview(sessionId) { it?.copy(status = InterviewStatus.Paused) } && store.setSkill(sessionId, null)

    fun pause(sessionId: String): Boolean = store.updateInterview(sessionId) { it?.copy(status = InterviewStatus.Paused) }

    fun resume(sessionId: String): Boolean {
        val interview = session(sessionId)?.interview ?: return false
        return store.updateInterview(sessionId) { it?.copy(status = InterviewStatus.Active) } &&
            store.setSkill(sessionId, interview.skill)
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

    fun revisit(sessionId: String, decisionId: String): Boolean =
        store.updateInterview(sessionId) { it?.revisit(decisionId) }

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
}
