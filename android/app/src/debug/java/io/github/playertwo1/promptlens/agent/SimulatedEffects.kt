package io.github.playertwo1.promptlens.agent

import io.github.playertwo1.promptlens.agent.autonomy.ActionRequest
import io.github.playertwo1.promptlens.agent.autonomy.EffectExecutor
import io.github.playertwo1.promptlens.agent.autonomy.EffectResult

/**
 * Executor de efeitos SIMULADO, só de debug e de teste. Não toca em arquivo, rede nem repositório: registra quais
 * efeitos a barreira liberou e confere a revisão do alvo antes de cada um. No release este tipo não existe.
 *
 * Comparar e trocar: a conferência da revisão e o registro do efeito acontecem sob o mesmo lock. Se o alvo mudou
 * desde a revisão esperada, devolve [EffectResult.Stale] sem registrar nada.
 */
class SimulatedEffects : EffectExecutor {
    val label: String = "[Simulado]"

    private val lock = Any()
    private val log = ArrayList<String>()
    private val revisions = HashMap<String, String>()

    val executedIds: List<String> get() = synchronized(lock) { log.toList() }

    fun clear() = synchronized(lock) { log.clear() }

    /** Simula uma mudança do alvo feita fora do app. O próximo efeito com a revisão antiga devolve Stale. */
    fun changeRevision(target: String, revision: String) = synchronized(lock) { revisions[target] = revision }

    override suspend fun execute(effectId: String, request: ActionRequest): EffectResult = synchronized(lock) {
        val current = revisions[request.identity.target] ?: DEFAULT_REVISION
        if (current != request.identity.targetRevision) return@synchronized EffectResult.Stale
        log += effectId
        EffectResult.Succeeded
    }

    private companion object {
        const val DEFAULT_REVISION = "r1"
    }
}

internal fun simulatedEffectExecutor(): EffectExecutor = SimulatedEffects()
