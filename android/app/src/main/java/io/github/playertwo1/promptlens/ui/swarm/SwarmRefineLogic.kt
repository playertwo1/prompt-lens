package io.github.playertwo1.promptlens.ui.swarm

import io.github.playertwo1.promptlens.core.ModeAdvice
import io.github.playertwo1.promptlens.core.ModeAnswers
import io.github.playertwo1.promptlens.core.ModeGoal
import io.github.playertwo1.promptlens.core.ModeHorizon
import io.github.playertwo1.promptlens.core.ModeNature
import io.github.playertwo1.promptlens.core.ModeSplit
import io.github.playertwo1.promptlens.core.SwarmTemplateId
import io.github.playertwo1.promptlens.core.WorkMode
import io.github.playertwo1.promptlens.core.WorkerSlice
import io.github.playertwo1.promptlens.core.recommendMode

/** A quarta pergunta só muda o resultado em trabalho amplo, independente e que não dura dias. */
internal fun modeNeedsGoal(split: ModeSplit?, nature: ModeNature?, horizon: ModeHorizon?): Boolean =
    split == ModeSplit.Independent && nature == ModeNature.Broad && horizon != null && horizon != ModeHorizon.Days

/** Recomendação, ou null enquanto faltar resposta. */
internal fun modeAdviceFor(
    split: ModeSplit?,
    nature: ModeNature?,
    horizon: ModeHorizon?,
    goal: ModeGoal?,
): ModeAdvice? {
    if (split == null || nature == null || horizon == null) return null
    if (goal == null && modeNeedsGoal(split, nature, horizon)) return null
    return recommendMode(ModeAnswers(split, nature, horizon, goal ?: ModeGoal.Build))
}

/** Modelo do Criador para o modo recomendado; agente único não tem modelo. */
internal fun templateFor(mode: WorkMode): SwarmTemplateId? = when (mode) {
    WorkMode.SingleAgent -> null
    WorkMode.Subagent -> SwarmTemplateId.Subagents
    else -> SwarmTemplateId.fromWireName(mode.wireName)
}

/** Modelos que mostram o contrato por worker. */
internal val SwarmTemplateId.hasWorkerContract: Boolean
    get() = this == SwarmTemplateId.SwarmParallelImpl ||
        this == SwarmTemplateId.SwarmCrossModel ||
        this == SwarmTemplateId.SwarmTestRepair

/**
 * Linhas do campo de fatias. Apagar o texto da única fatia deixa uma linha vazia,
 * para os campos opcionais dela não sumirem.
 */
internal fun sliceLines(old: List<WorkerSlice>, text: String): List<String> =
    if (text.isEmpty() && old.size == 1) listOf("") else splitPromptLines(text)

/**
 * Reaproveita os campos opcionais ao editar as linhas: (1) cada linha pega a primeira fatia antiga
 * livre com o mesmo `owns`; (2) se a quantidade não mudou, a linha sem par pega a de mesmo índice,
 * se livre; (3) o resto começa vazio.
 */
internal fun mergeSlices(old: List<WorkerSlice>, lines: List<String>): List<WorkerSlice> {
    val used = BooleanArray(old.size)
    val matched = lines.map { line ->
        val i = old.indices.firstOrNull { !used[it] && old[it].owns == line }
        if (i != null) used[i] = true
        i?.let(old::get)
    }
    return lines.mapIndexed { i, line ->
        matched[i] ?: if (old.size == lines.size && !used[i]) {
            used[i] = true
            old[i].copy(owns = line)
        } else {
            WorkerSlice(owns = line)
        }
    }
}
