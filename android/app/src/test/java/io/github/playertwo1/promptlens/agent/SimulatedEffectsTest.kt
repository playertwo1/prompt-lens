package io.github.playertwo1.promptlens.agent

import io.github.playertwo1.promptlens.agent.autonomy.ActionKind
import io.github.playertwo1.promptlens.agent.autonomy.ActionPresentation
import io.github.playertwo1.promptlens.agent.autonomy.ActionRequest
import io.github.playertwo1.promptlens.agent.autonomy.EffectResult
import kotlinx.coroutines.test.runTest
import org.junit.Test

/** O executor simulado de debug confere a revisão esperada no próprio efeito, como o contrato de EffectExecutor pede. */
class SimulatedEffectsTest {
    private fun request(revision: String) = ActionRequest(
        sessionId = "s1",
        account = AccountRef("simulado", "conta"),
        projectId = "atlas",
        kind = ActionKind.EditReversible,
        target = "src/A.kt",
        targetRevision = revision,
        requestedByUser = false,
        arguments = "patch",
        presentation = ActionPresentation("Editar", "src/A.kt", "- a\n+ b", "Altera 1 arquivo"),
        available = true,
    )

    @Test
    fun revisionChangedAfterApprovalIsStaleAndDoesNothing() = runTest {
        val effects = SimulatedEffects()
        assertEquals(EffectResult.Succeeded, effects.execute("e1", request("r1")))

        effects.changeRevision("src/A.kt", "r2")
        assertEquals(EffectResult.Stale, effects.execute("e2", request("r1")))
        assertEquals(listOf("e1"), effects.executedIds)

        assertEquals(EffectResult.Succeeded, effects.execute("e3", request("r2")))
        assertEquals(listOf("e1", "e3"), effects.executedIds)
    }
}
