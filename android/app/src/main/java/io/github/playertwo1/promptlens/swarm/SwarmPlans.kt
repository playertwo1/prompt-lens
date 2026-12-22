package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.agent.AccountRef

/** Papéis que entregam trabalho; os demais conferem, contestam ou decidem. */
val SwarmRole.produces: Boolean
    get() = this == SwarmRole.Worker || this == SwarmRole.Executor || this == SwarmRole.Debater || this == SwarmRole.Candidate

/** Quantidade de entregas que a pessoa pode ter em cada modo. Boost tem sempre um candidato. */
fun SwarmMode.deliveries(): IntRange = when (this) {
    SwarmMode.Parallel -> 2..6
    SwarmMode.Boost -> 1..1
    SwarmMode.Teamwork -> 1..5
    SwarmMode.Debate -> 2..4
}

/** Chamadas de uma rodada de correção. */
fun callsPerRound(plan: SwarmPlan): Int = when (plan.mode) {
    SwarmMode.Boost -> plan.tasks.size
    SwarmMode.Teamwork -> 2
    SwarmMode.Parallel, SwarmMode.Debate -> 0
}

/** Máximo de chamadas que o roteiro do modo pode fazer sem repetição pedida pela pessoa. */
fun estimateCalls(plan: SwarmPlan): Int {
    val producers = plan.tasks.count { it.role.produces }
    return when (plan.mode) {
        SwarmMode.Parallel -> plan.tasks.size
        SwarmMode.Boost -> plan.tasks.size * plan.budget.maxIterations
        SwarmMode.Teamwork -> producers * 2 * plan.budget.maxIterations
        // Cada proposta, uma crítica de cada autor às demais e o árbitro.
        SwarmMode.Debate -> producers * 2 + 1
    }
}

fun canAddRound(run: SwarmRun): Boolean =
    (run.plan.mode == SwarmMode.Boost || run.plan.mode == SwarmMode.Teamwork) &&
        run.status == SwarmTaskStatus.Completed && run.outcome == SwarmOutcome.Partial && run.openObjections().isNotEmpty()

/** Contas que recebem o contexto do plano. */
fun SwarmPlan.accounts(): Set<AccountRef> = tasks.mapTo(LinkedHashSet()) { it.account }

/**
 * Refaz as dependências fixas do modo depois de uma edição. No Paralelo, o integrador espera todas as
 * entregas e o verificador espera o integrador; as dependências entre entregas são escolha da pessoa.
 */
fun SwarmPlan.relinked(): SwarmPlan {
    val producers = tasks.filter { it.role.produces }.map { it.id }
    val integrators = tasks.filter { it.role == SwarmRole.Integrator }.map { it.id }
    val known = producers.toSet()
    return copy(
        tasks = tasks.map { task ->
            when (mode) {
                SwarmMode.Parallel -> when (task.role) {
                    SwarmRole.Integrator -> task.copy(dependsOn = producers)
                    SwarmRole.Verifier -> task.copy(dependsOn = integrators.ifEmpty { producers })
                    else -> task.copy(dependsOn = task.dependsOn.filter { it in known })
                }
                SwarmMode.Teamwork -> if (task.role.produces) {
                    task.copy(dependsOn = listOfNotNull(producers.getOrNull(producers.indexOf(task.id) - 1)))
                } else {
                    task.copy(dependsOn = emptyList())
                }
                SwarmMode.Boost -> if (task.role.produces) task.copy(dependsOn = emptyList()) else task.copy(dependsOn = producers)
                SwarmMode.Debate -> if (task.role.produces) task.copy(dependsOn = emptyList()) else task.copy(dependsOn = producers)
            }
        },
    )
}

/** Acrescenta uma entrega depois da última, com a conta e o modelo dela. */
fun SwarmPlan.withDelivery(id: String, title: String): SwarmPlan {
    val last = tasks.indexOfLast { it.role.produces }
    if (last < 0 || tasks.count { it.role.produces } >= mode.deliveries().last) return this
    val added = tasks[last].copy(id = id, title = title, instructions = "", dependsOn = emptyList())
    return copy(tasks = tasks.take(last + 1) + added + tasks.drop(last + 1)).relinked()
}

fun SwarmPlan.withoutDelivery(id: String): SwarmPlan {
    val target = tasks.firstOrNull { it.id == id } ?: return this
    if (!target.role.produces || tasks.count { it.role.produces } <= mode.deliveries().first) return this
    return copy(tasks = tasks.filter { it.id != id }).relinked()
}

fun SwarmPlan.edit(id: String, change: (SwarmTaskSpec) -> SwarmTaskSpec): SwarmPlan =
    copy(tasks = tasks.map { if (it.id == id) change(it) else it }).relinked()
