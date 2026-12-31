package io.github.playertwo1.promptlens.agent

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.dropWhile
import kotlinx.coroutines.flow.launchIn
import kotlinx.coroutines.flow.onEach

/** Mantém o processo ativo entre [start] e [stop]. */
interface WorkKeepAlive {
    fun start()
    fun stop()
}

/**
 * Único ponto que liga e desliga o [keepAlive]: ligado enquanto qualquer fluxo de [busy] for verdadeiro.
 * Um só coletor, então start e stop nunca se cruzam, mesmo com operações curtas em sequência.
 */
internal fun keepAliveWhileBusy(scope: CoroutineScope, busy: List<Flow<Boolean>>, keepAlive: WorkKeepAlive): Job = combine(busy) { flags -> flags.any { it } }
    .distinctUntilChanged()
    .dropWhile { !it }
    .onEach { working -> if (working) keepAlive.start() else keepAlive.stop() }
    .launchIn(scope)
