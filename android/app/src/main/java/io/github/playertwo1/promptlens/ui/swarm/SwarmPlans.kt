package io.github.playertwo1.promptlens.ui.swarm

import io.github.playertwo1.promptlens.agent.BackgroundGeneration
import io.github.playertwo1.promptlens.core.SwarmPromptDraft
import io.github.playertwo1.promptlens.swarm.SwarmDraft
import io.github.playertwo1.promptlens.swarm.SwarmEnhanceResult
import io.github.playertwo1.promptlens.swarm.SwarmHub
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

/**
 * Plano de Enxame aberto e os que foram trocados por outro com a geração ainda não vista. Tudo só em memória,
 * inclusive o de conversa privada.
 */
class SwarmPlans(
    private val hub: SwarmHub,
    private val generation: BackgroundGeneration<SwarmEnhanceResult>,
) {
    data class Parked(
        val seed: String?,
        val draft: SwarmDraft,
        val prompt: SwarmPromptDraft?,
        val form: SwarmDynamicState?,
    )

    /** De onde veio o plano em montagem: voltar à mesma origem reaproveita o que já foi digitado. */
    private var seed: String? = null
    private var form: Pair<String, SwarmDynamicState>? = null

    private val _parked = MutableStateFlow<List<Parked>>(emptyList())
    val parked: StateFlow<List<Parked>> = _parked.asStateFlow()

    fun isOpen(seed: String): Boolean = hub.draft.value != null && this.seed == seed

    /** Abre um plano novo. O anterior só é guardado se tem geração em andamento ou resultado não visto. */
    fun open(seed: String, draft: SwarmDraft) {
        parkCurrent()
        hub.setDraft(draft)
        this.seed = seed
        form = null
    }

    /** Volta a um plano guardado, com o que foi digitado e as opções escolhidas. */
    fun resume(planId: String): Boolean {
        val plan = _parked.value.firstOrNull { it.draft.plan.id == planId } ?: return false
        parkCurrent()
        _parked.update { list -> list.filterNot { it.draft.plan.id == planId } }
        hub.setDraft(plan.draft)
        plan.prompt?.let { prompt -> hub.ensurePromptDraft(planId) { prompt } }
        seed = plan.seed
        form = plan.form?.let { planId to it }
        return true
    }

    fun formOf(planId: String): SwarmDynamicState? = form?.takeIf { it.first == planId }?.second

    fun keepForm(planId: String, state: SwarmDynamicState) {
        form = planId to state
    }

    /** Fontes apagadas: textos gerados com elas não ficam guardados. */
    fun clear() {
        form = null
        _parked.value = emptyList()
    }

    private fun parkCurrent() {
        val draft = hub.draft.value ?: return
        val id = draft.plan.id
        if (id !in generation.state.value) return
        val prompt = hub.promptDraft.value?.takeIf { it.first == id }?.second
        _parked.update { it + Parked(seed, draft, prompt, formOf(id)) }
    }
}
