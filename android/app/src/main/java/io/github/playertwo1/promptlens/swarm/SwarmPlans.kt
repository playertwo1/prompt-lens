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
    plan.routine?.let { routine ->
        if (routine.isolatedStepId != null) return 1
        val compiled = compileRoutine(routine.spec, routine.subroutines)
        return maxOf(compiled.totalCalls, plan.tasks.size)
    }
    val producers = plan.tasks.count { it.role.produces }
    return when (plan.mode) {
        SwarmMode.Parallel -> plan.tasks.size
        SwarmMode.Boost -> plan.tasks.size * plan.budget.maxIterations
        SwarmMode.Teamwork -> producers * 2 * plan.budget.maxIterations
        // Cada proposta, uma crítica (de cada crítico ou, sem eles, de cada autor) e o árbitro.
        SwarmMode.Debate -> {
            val critics = plan.tasks.count { it.role == SwarmRole.Critic }
            producers + (if (critics > 0) critics else producers) + 1
        }
    }
}

fun canAddRound(run: SwarmRun): Boolean = (run.plan.mode == SwarmMode.Boost || run.plan.mode == SwarmMode.Teamwork) &&
    run.status == SwarmTaskStatus.Completed &&
    run.outcome == SwarmOutcome.Partial &&
    (run.openObjections().isNotEmpty() || run.plan.tasks.any { run.discardedReview(it.id) != null })

/** Contas que recebem o contexto do plano. */
fun SwarmPlan.accounts(): Set<AccountRef> = tasks.mapTo(LinkedHashSet()) { it.account }

/**
 * Refaz as dependências fixas do modo depois de uma edição. No Paralelo, o integrador espera todas as
 * entregas e o verificador espera o integrador; as dependências entre entregas são escolha da pessoa.
 */
fun SwarmPlan.relinked(): SwarmPlan {
    if (routine != null) return this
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

fun SwarmPlan.edit(id: String, change: (SwarmTaskSpec) -> SwarmTaskSpec): SwarmPlan = copy(tasks = tasks.map { if (it.id == id) change(it) else it }).relinked()

/** Conta e modelo escolhidos para um papel, com os nomes que a tela mostra. */
data class SwarmSeat(
    val account: AccountRef,
    val modelId: String,
    val accountName: String = "",
    val modelName: String = "",
)

private fun SwarmMode.crew(): List<SwarmRole> = when (this) {
    SwarmMode.Parallel -> listOf(SwarmRole.Worker, SwarmRole.Worker, SwarmRole.Integrator, SwarmRole.Verifier)
    SwarmMode.Boost -> listOf(SwarmRole.Candidate, SwarmRole.Challenger, SwarmRole.Verifier)
    SwarmMode.Teamwork -> listOf(SwarmRole.Executor, SwarmRole.Executor, SwarmRole.Reviewer)
    SwarmMode.Debate -> listOf(SwarmRole.Debater, SwarmRole.Debater, SwarmRole.Arbiter)
}

/**
 * Monta a equipe padrão de [mode] com todos os papéis em [seat]. Objetivo, critérios e contexto de [base]
 * ficam, então trocar de modo não perde o que a pessoa escreveu. [title] recebe o papel e o número da
 * entrega entre as do mesmo papel, a partir de 1.
 */
fun crewPlan(base: SwarmPlan, mode: SwarmMode, seat: SwarmSeat, newId: () -> String, title: (SwarmRole, Int) -> String): SwarmPlan {
    val count = HashMap<SwarmRole, Int>()
    val tasks = mode.crew().map { role ->
        val number = (count[role] ?: 0) + 1
        count[role] = number
        SwarmTaskSpec(
            id = newId(),
            title = title(role, number),
            role = role,
            account = seat.account,
            modelId = seat.modelId,
            accountName = seat.accountName,
            modelName = seat.modelName,
        )
    }
    val plan = base.copy(mode = mode, tasks = tasks, budget = SwarmBudget(1, 2, 2)).relinked()
    return plan.copy(budget = plan.budget.copy(maxCalls = estimateCalls(plan)))
}
