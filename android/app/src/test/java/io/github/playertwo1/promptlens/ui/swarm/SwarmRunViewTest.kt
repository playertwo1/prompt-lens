package io.github.playertwo1.promptlens.ui.swarm

import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.swarm.ArtifactRef
import io.github.playertwo1.promptlens.swarm.SwarmArtifact
import io.github.playertwo1.promptlens.swarm.SwarmBudget
import io.github.playertwo1.promptlens.swarm.SwarmMode
import io.github.playertwo1.promptlens.swarm.SwarmOutcome
import io.github.playertwo1.promptlens.swarm.SwarmPlan
import io.github.playertwo1.promptlens.swarm.SwarmReview
import io.github.playertwo1.promptlens.swarm.SwarmRole
import io.github.playertwo1.promptlens.swarm.SwarmRoutine
import io.github.playertwo1.promptlens.swarm.SwarmRun
import io.github.playertwo1.promptlens.swarm.SwarmTaskSpec
import io.github.playertwo1.promptlens.swarm.SwarmTaskState
import io.github.playertwo1.promptlens.swarm.SwarmTaskStatus
import io.github.playertwo1.promptlens.swarm.Verdict
import io.github.playertwo1.promptlens.swarm.pilotRoutine
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SwarmRunViewTest {
    private val account = AccountRef("simulado", "conta", null)

    private fun task(id: String, role: SwarmRole) = SwarmTaskSpec(id = id, title = id, role = role, account = account, modelId = "m")

    private fun run(
        mode: SwarmMode,
        tasks: List<SwarmTaskSpec>,
        status: SwarmTaskStatus = SwarmTaskStatus.Completed,
        outcome: SwarmOutcome? = SwarmOutcome.Complete,
        states: Map<String, SwarmTaskStatus> = emptyMap(),
        artifacts: List<SwarmArtifact> = emptyList(),
        reviews: List<SwarmReview> = emptyList(),
        summary: String? = null,
    ) = SwarmRun(
        id = "r",
        plan = SwarmPlan("p", 1, mode, "objetivo", budget = SwarmBudget(8, 2, 2), tasks = tasks),
        status = status,
        outcome = outcome,
        tasks = tasks.associate { spec ->
            val latest = artifacts.lastOrNull { it.id == spec.id && !it.invalidated }
            spec.id to SwarmTaskState(
                taskId = spec.id,
                status = states[spec.id] ?: SwarmTaskStatus.Completed,
                latestArtifactId = latest?.id,
                latestArtifactVersion = latest?.version ?: 0,
            )
        },
        artifacts = artifacts,
        reviews = reviews,
        finalSummary = summary,
        createdAt = 0,
        updatedAt = 0,
    )

    @Test
    fun everyRoutineStepIsCounted() {
        val base = run(SwarmMode.Parallel, listOf(task("planejar", SwarmRole.Worker), task("revisar", SwarmRole.Verifier)))
        assertEquals(listOf("planejar"), countedTasks(base).map { it.id })
        val routine = base.copy(plan = base.plan.copy(routine = SwarmRoutine(pilotRoutine())))
        assertEquals(listOf("planejar", "revisar"), countedTasks(routine).map { it.id })
    }

    private fun artifact(id: String, version: Int, step: String, content: String = "texto $id $version") = SwarmArtifact(id, version, id, SwarmRole.Worker, account, "m", content, createdAt = 0, step = step)

    private fun review(response: SwarmArtifact, target: SwarmArtifact, verdict: Verdict, objections: List<String> = emptyList()) = SwarmReview(
        "${response.id}@${response.version}", response.taskId, SwarmRole.Reviewer, account, "m",
        target.id, target.version, verdict, objections, createdAt = 0,
    )

    @Test
    fun estadoGeralCombinaStatusResultadoEPausa() {
        val tasks = listOf(task("a", SwarmRole.Worker))
        fun state(status: SwarmTaskStatus, outcome: SwarmOutcome?, summary: String? = "x") = runState(run(SwarmMode.Parallel, tasks, status, outcome, summary = summary))

        assertEquals(RunState.Running, state(SwarmTaskStatus.Running, null))
        assertEquals(RunState.Complete, state(SwarmTaskStatus.Completed, SwarmOutcome.Complete))
        assertEquals(RunState.Partial, state(SwarmTaskStatus.Failed, SwarmOutcome.Partial))
        assertEquals(RunState.Failed, state(SwarmTaskStatus.Failed, SwarmOutcome.Partial, summary = null))
        assertEquals(RunState.Refused, state(SwarmTaskStatus.Completed, SwarmOutcome.Refused))
        assertEquals(RunState.NeedsInput, state(SwarmTaskStatus.Completed, SwarmOutcome.NeedsInput))
        assertEquals(RunState.Uncertain, state(SwarmTaskStatus.Uncertain, SwarmOutcome.Partial))
        assertEquals(RunState.Cancelled, state(SwarmTaskStatus.Cancelled, SwarmOutcome.Interrupted))
        assertEquals(RunState.Interrupted, state(SwarmTaskStatus.Interrupted, SwarmOutcome.Interrupted))
        assertEquals(
            RunState.Paused,
            runState(run(SwarmMode.Parallel, tasks, SwarmTaskStatus.Interrupted).copy(paused = true)),
        )
    }

    @Test
    fun verificadorQueNaoAprovaApareceComOMotivo() {
        val tasks = listOf(task("i", SwarmRole.Integrator), task("v", SwarmRole.Verifier))
        val final = artifact("i", 1, "")
        fun refusing(verdict: Verdict, invalidated: Boolean = false) = refusingReview(
            run(
                SwarmMode.Parallel,
                tasks,
                artifacts = listOf(final),
                reviews = listOf(
                    review(artifact("v", 1, ""), final, verdict, listOf("falta o motivo"))
                        .copy(reviewerRole = SwarmRole.Verifier, invalidated = invalidated),
                ),
            ),
            "v",
        )

        assertEquals(listOf("falta o motivo"), refusing(Verdict.Reject)?.objections)
        assertEquals(Verdict.Invalid, refusing(Verdict.Invalid)?.verdict)
        assertEquals(null, refusing(Verdict.Approve))
        assertEquals(null, refusing(Verdict.Reject, invalidated = true))
    }

    @Test
    fun repetirSoFalhaOuIncertoComEnxameParado() {
        val tasks = listOf(task("a", SwarmRole.Worker), task("b", SwarmRole.Worker), task("c", SwarmRole.Integrator))
        val states = mapOf("a" to SwarmTaskStatus.Failed, "b" to SwarmTaskStatus.Uncertain, "c" to SwarmTaskStatus.Blocked)
        val stopped = run(SwarmMode.Parallel, tasks, SwarmTaskStatus.Uncertain, states = states)

        assertTrue(canRetry(stopped, "a"))
        assertTrue(canRetry(stopped, "b"))
        assertFalse(canRetry(stopped, "c"))
        assertFalse(canRetry(stopped.copy(status = SwarmTaskStatus.Running), "a"))
    }

    @Test
    fun paradaAvisaQuantasChamadasEstavamEmAndamento() {
        val tasks = listOf(task("a", SwarmRole.Worker), task("b", SwarmRole.Worker), task("c", SwarmRole.Integrator))
        val states = mapOf("b" to SwarmTaskStatus.Interrupted, "c" to SwarmTaskStatus.Pending)
        val paused = run(SwarmMode.Parallel, tasks, SwarmTaskStatus.Interrupted, states = states)

        assertEquals(1, stoppedInFlight(paused))
        assertEquals(1, stoppedInFlight(paused.copy(status = SwarmTaskStatus.Cancelled)))
        assertEquals(0, stoppedInFlight(paused.copy(status = SwarmTaskStatus.Running)))
        assertEquals(0, stoppedInFlight(run(SwarmMode.Parallel, tasks, SwarmTaskStatus.Interrupted)))
    }

    @Test
    fun tarefaParadaPeloLimitePodeSerRepetida() {
        val tasks = listOf(task("a", SwarmRole.Worker), task("v", SwarmRole.Verifier).copy(dependsOn = listOf("a")))
        val states = mapOf("v" to SwarmTaskStatus.Pending)
        val stopped = run(SwarmMode.Parallel, tasks, outcome = SwarmOutcome.Partial, states = states).copy(callsSpent = 8)

        assertTrue(canRetry(stopped, "v"))
        assertFalse(canRetry(stopped.copy(callsSpent = 7), "v"))
        assertFalse(canRetry(stopped.copy(status = SwarmTaskStatus.Interrupted), "v"))
        assertFalse(canRetry(stopped.copy(tasks = stopped.tasks + ("a" to SwarmTaskState("a"))), "v"))
    }

    @Test
    fun cadaCodigoDeFalhaTemTexto() {
        val codes = listOf(
            "reauth", "forbidden", "usage_limit", "offline", "outcome_unknown", "service_unavailable",
            "storage_unavailable", "browser_unavailable", "login_timed_out", "model_unavailable", "refused",
            "output_limit", "request_too_large", "approval_required", "account_unavailable", "source_blocked",
            "source_unconfirmed", "mask_failed",
        )

        assertEquals(codes.size, codes.map(::failureText).toSet().size)
        assertFalse(R.string.swarm_fail_unexpected in codes.map(::failureText))
        assertEquals(R.string.swarm_fail_unexpected, failureText("outro"))
    }

    @Test
    fun marcoAtualEVersaoAntiga() {
        val tasks = listOf(task("a", SwarmRole.Executor), task("b", SwarmRole.Executor), task("r", SwarmRole.Reviewer))
        val v1 = artifact("a", 1, "execute:a:1").copy(invalidated = true)
        val v2 = artifact("a", 2, "execute:a:2")
        val response = artifact("r", 1, "review:a:2")
        val accepted = run(
            SwarmMode.Teamwork,
            tasks,
            artifacts = listOf(v1, v2, response),
            reviews = listOf(review(response, v2, Verdict.Approve)),
        )

        assertTrue(isAccepted(accepted, "a"))
        assertEquals(1, currentMilestone(accepted))
        assertEquals(0, currentMilestone(accepted.copy(reviews = emptyList())))
        assertTrue(isStale(accepted, v1))
        assertFalse(isStale(accepted, v2))
    }

    @Test
    fun resultadoRevisadoContaMarcosEPegaAMaiorVersao() {
        val tasks = listOf(task("a", SwarmRole.Executor), task("b", SwarmRole.Executor), task("r", SwarmRole.Reviewer))
        val a2 = artifact("a", 2, "execute:a:2")
        val b1 = artifact("b", 1, "execute:b:1")
        val first = artifact("r", 1, "review:a:2")
        val second = artifact("r", 2, "review:b:1")
        val done = run(
            SwarmMode.Teamwork,
            tasks,
            artifacts = listOf(artifact("a", 1, "execute:a:1").copy(invalidated = true), a2, b1, first, second),
            reviews = listOf(review(first, a2, Verdict.Approve), review(second, b1, Verdict.Approve)),
        )

        assertTrue(isRevised(done))
        assertEquals(2, approvedMilestones(done))
        assertEquals(2, deliveredVersion(done))
        assertEquals("r@2", lastReview(done)?.id)
        assertFalse(isRevised(done.copy(outcome = SwarmOutcome.Partial)))
        assertFalse(isRevised(done.copy(plan = done.plan.copy(mode = SwarmMode.Boost))))
    }

    @Test
    fun oQueMudouVemDosPareceresSobreVersoesAnterioresAAceita() {
        fun asked(number: Int, received: Int, declared: Int, verdict: Verdict, vararg objections: String): Pair<SwarmArtifact, SwarmReview> {
            val answer = artifact("r", number, "review:a:$number").copy(inputRefs = listOf(ArtifactRef("a", received)))
            val stale = declared < 3
            return answer to review(answer, artifact("a", declared, ""), verdict)
                .copy(objections = objections.toList(), invalidated = stale)
        }
        val answers = listOf(
            asked(1, 1, 1, Verdict.Reject, "falta X", "falta Y"),
            // Recebeu a versão 2 e disse avaliar a 1: não vale como pedido.
            asked(2, 2, 1, Verdict.Reject, "engano"),
            asked(3, 3, 3, Verdict.Approve),
        )
        val done = run(
            SwarmMode.Teamwork,
            listOf(task("a", SwarmRole.Executor), task("r", SwarmRole.Reviewer)),
            artifacts = (1..3).map { artifact("a", it, "execute:a:$it").copy(invalidated = it < 3) } + answers.map { it.first },
            reviews = answers.map { it.second },
        )
        assertEquals(listOf("falta X", "falta Y"), fixedObjections(done))
        assertTrue(fixedObjections(done.copy(reviews = done.reviews.dropLast(1))).isEmpty())
    }

    @Test
    fun tituloDoPromptEmUmaLinhaDeAte60Caracteres() {
        assertEquals("Plano de busca", promptTitle("  Plano de\n\n busca "))
        assertEquals("a".repeat(60), promptTitle("a".repeat(90)))
        assertEquals("a".repeat(59), promptTitle("a".repeat(59) + " resto"))
        assertEquals("a".repeat(59), promptTitle("a".repeat(59) + "\uD83D\uDE00"))
    }

    @Test
    fun etapasDoBoostSeguemAsRodadas() {
        val tasks = listOf(task("c", SwarmRole.Candidate), task("d", SwarmRole.Challenger))
        val first = artifact("c", 1, "candidate:1")
        val counter = artifact("d", 1, "challenge:1")
        val rejected = review(counter, first, Verdict.Reject, listOf("falha"))
        val running = run(
            SwarmMode.Boost,
            tasks,
            SwarmTaskStatus.Running,
            null,
            states = mapOf("c" to SwarmTaskStatus.Running),
            artifacts = listOf(first, counter),
            reviews = listOf(rejected),
        ).copy(iterationsUsed = 2)

        val stages = boostStages(running)
        assertEquals(
            listOf(StageState.Done, StageState.Done, StageState.Active, StageState.Pending),
            stages.map { it.state },
        )
        assertEquals(0.5f, boostFraction(running, stages))

        val approved = review(counter, first, Verdict.Approve)
        val done = run(SwarmMode.Boost, tasks, artifacts = listOf(first, counter), reviews = listOf(approved))
        assertEquals(
            listOf(StageState.Done, StageState.Done, StageState.Skipped, StageState.Skipped),
            boostStages(done).map { it.state },
        )
        assertEquals(1f, boostFraction(done, boostStages(done)))
    }

    @Test
    fun autoriaSoDoQueEntrouNoTextoFinal() {
        val tasks = listOf(task("a", SwarmRole.Worker), task("i", SwarmRole.Integrator))
        val artifacts = listOf(artifact("a", 1, "", "parte"), artifact("i", 1, "", "texto integrado"))
        val done = run(SwarmMode.Parallel, tasks, artifacts = artifacts, summary = "texto integrado")

        assertEquals(listOf("i"), finalAuthors(done).map { it.id })
    }
}
