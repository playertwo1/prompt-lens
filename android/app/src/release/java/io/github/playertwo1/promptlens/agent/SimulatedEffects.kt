package io.github.playertwo1.promptlens.agent

import io.github.playertwo1.promptlens.agent.autonomy.EffectExecutor

/** Release: não há executor simulado e não há ferramentas; qualquer efeito falha sem acontecer. */
internal fun simulatedEffectExecutor(): EffectExecutor = NoToolsExecutor
