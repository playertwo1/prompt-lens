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
    Sucesso("sucesso");

    companion object {
        fun fromWire(raw: String): DimensionId? = entries.firstOrNull { it.wire == raw.trim().lowercase() }
    }
}

enum class DimensionState(val wire: String) {
    Clara("clara"),
    Parcial("parcial"),
    Ausente("ausente");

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
) {
    val current: Decision? get() = decisions.firstOrNull { it.id == currentId }
    val decided: List<Decision> get() = decisions.filter { it.status == DecisionStatus.Decided }
    val open: List<Decision> get() = decisions.filter { it.status != DecisionStatus.Decided }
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

        // resolved só retira pergunta pendente e nunca respondida.
        val removedIds = HashSet<String>()
        reply.resolved.forEach { id ->
            val existing = byId[id]
            if (existing != null && existing.status == DecisionStatus.Pending && existing.answer == null) {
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
        )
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
            put("proposal", buildJsonObject {
                put("messageId", p.messageId)
                put("skillId", p.skillId)
                put("basedOn", p.basedOn)
                put("edited", p.edited)
            })
        }
        if (interview.dimensions.isNotEmpty()) {
            put("dimensions", buildJsonArray {
                interview.dimensions.forEach { dim ->
                    add(buildJsonObject {
                        put("id", dim.id.wire)
                        put("state", dim.state.wire)
                        dim.quote?.let { put("quote", it) }
                    })
                }
            })
        }
        interview.cycle?.let { c ->
            put("cycle", buildJsonObject {
                put("asked", c.asked)
                put("limit", c.limit)
            })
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

internal fun JsonObject.strings(key: String): List<String> =
    (this[key] as? JsonArray).orEmpty().mapNotNull { (it as? JsonPrimitive)?.contentOrNull }
