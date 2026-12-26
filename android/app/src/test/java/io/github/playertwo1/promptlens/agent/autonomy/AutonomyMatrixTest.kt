package io.github.playertwo1.promptlens.agent.autonomy

import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

/** Como a matriz D7 trata uma ação dentro do escopo, disponível e conhecida. */
private enum class Rule { Auto, Confirm, AutoIfRequested }

/** Matriz D7 escrita à mão (não derivada da política): tipo de ação × Supervisionado, Moderado, Avançado. */
private val MATRIX: Map<ActionKind, List<Rule>> = mapOf(
    ActionKind.ReadProject to listOf(Rule.Auto, Rule.Auto, Rule.Auto),
    ActionKind.EditReversible to listOf(Rule.Confirm, Rule.Auto, Rule.Auto),
    ActionKind.RunIsolatedTest to listOf(Rule.Confirm, Rule.Auto, Rule.Auto),
    ActionKind.Commit to listOf(Rule.Confirm, Rule.Confirm, Rule.AutoIfRequested),
    ActionKind.CreateBranch to listOf(Rule.Confirm, Rule.Confirm, Rule.AutoIfRequested),
    ActionKind.Push to listOf(Rule.Confirm, Rule.Confirm, Rule.AutoIfRequested),
    ActionKind.OpenPullRequest to listOf(Rule.Confirm, Rule.Confirm, Rule.AutoIfRequested),
    ActionKind.DeleteData to listOf(Rule.Confirm, Rule.Confirm, Rule.Confirm),
    ActionKind.ExpandScope to listOf(Rule.Confirm, Rule.Confirm, Rule.Confirm),
    ActionKind.Merge to listOf(Rule.Confirm, Rule.Confirm, Rule.Confirm),
    ActionKind.DeleteBranch to listOf(Rule.Confirm, Rule.Confirm, Rule.Confirm),
    ActionKind.ExternalWorkflow to listOf(Rule.Confirm, Rule.Confirm, Rule.Confirm),
    ActionKind.CreateTag to listOf(Rule.Confirm, Rule.Confirm, Rule.Confirm),
    ActionKind.PublishRelease to listOf(Rule.Confirm, Rule.Confirm, Rule.Confirm),
)

/** Cada combinação de ação × modo × solicitada × dentro do escopo × disponível (15 × 3 × 2 × 2 × 2 = 360 casos). */
@RunWith(Parameterized::class)
class AutonomyMatrixTest(
    private val kind: ActionKind,
    private val mode: AutonomyMode,
    private val requested: Boolean,
    private val inScope: Boolean,
    private val available: Boolean,
) {
    @Test
    fun decisionFollowsTheMatrix() {
        val expected = when {
            !available -> AutonomyDecision.Block(BlockReason.Unavailable)
            kind == ActionKind.Unknown -> AutonomyDecision.Block(BlockReason.UnknownAction)
            !inScope && kind != ActionKind.ExpandScope -> AutonomyDecision.Block(BlockReason.OutOfScope)
            else -> when (MATRIX.getValue(kind)[mode.ordinal]) {
                Rule.Auto -> AutonomyDecision.Allow
                Rule.Confirm -> AutonomyDecision.RequireApproval
                Rule.AutoIfRequested -> if (requested) AutonomyDecision.Allow else AutonomyDecision.RequireApproval
            }
        }
        val actual = AutonomyPolicy.decide(mode, request(kind, requested = requested, available = available), inScope)
        assertEquals(expected, actual, "kind=$kind mode=$mode requested=$requested inScope=$inScope available=$available")
        // Na dúvida nunca permite: sem disponibilidade, sem escopo (salvo ampliar) ou desconhecida, jamais Allow.
        if (!available || kind == ActionKind.Unknown || (!inScope && kind != ActionKind.ExpandScope)) {
            assertTrue(actual != AutonomyDecision.Allow)
        }
        // Merge, branch, workflow externo, tag, release, exclusão e ampliação: nunca automáticos em modo algum.
        if (kind in ALWAYS_CONFIRM) assertTrue(actual != AutonomyDecision.Allow)
    }

    companion object {
        private val ALWAYS_CONFIRM = setOf(
            ActionKind.DeleteData,
            ActionKind.ExpandScope,
            ActionKind.Merge,
            ActionKind.DeleteBranch,
            ActionKind.ExternalWorkflow,
            ActionKind.CreateTag,
            ActionKind.PublishRelease,
        )

        @JvmStatic
        @Parameterized.Parameters(name = "{0} {1} solicitada={2} escopo={3} disponivel={4}")
        fun cases(): List<Array<Any>> = buildList {
            for (kind in ActionKind.entries) {
                for (mode in AutonomyMode.entries) {
                    for (requested in listOf(false, true)) {
                        for (inScope in listOf(false, true)) {
                            for (available in listOf(false, true)) {
                                add(arrayOf(kind, mode, requested, inScope, available))
                            }
                        }
                    }
                }
            }
        }
    }
}

class AutonomyPolicyRulesTest {
    @Test
    fun matrixHasARowForEveryKnownKind() {
        assertEquals(ActionKind.entries.toSet() - ActionKind.Unknown, MATRIX.keys)
    }

    @Test
    fun incompleteIdentityIsNeverAllowedInAnyMode() {
        for (mode in AutonomyMode.entries) {
            for (kind in ActionKind.entries.filter { it != ActionKind.Unknown }) {
                val blanks = listOf(
                    request(kind, target = " "),
                    request(kind, revision = ""),
                    request(kind, project = null),
                    request(kind, session = ""),
                )
                for (incomplete in blanks) {
                    assertEquals(
                        AutonomyDecision.Block(BlockReason.IdentityIncomplete),
                        AutonomyPolicy.decide(mode, incomplete, inScope = true),
                        "kind=$kind mode=$mode",
                    )
                }
            }
        }
    }

    @Test
    fun fingerprintChangesWithRevisionArgumentsTargetOriginAndAccount() {
        val base = identity(ActionKind.Push)
        val variants = listOf(
            identity(ActionKind.Push, revision = "r2"),
            identity(ActionKind.Push, arguments = "outro"),
            identity(ActionKind.Push, target = "origin/outra"),
            identity(ActionKind.Push, requested = false),
            identity(ActionKind.Push, account = ACCOUNT_B),
            identity(ActionKind.Push, session = "s2"),
            identity(ActionKind.Push, project = "outro"),
        )
        variants.forEach { assertTrue(it.fingerprint != base.fingerprint) }
        assertEquals(base.fingerprint, identity(ActionKind.Push).fingerprint)
    }

    @Test
    fun scopeGrantCoversOnlyItsAccountAndProjects() {
        val grant = ScopeGrant(ACCOUNT_A, setOf(PROJECT))
        assertTrue(grant.covers(identity(ActionKind.ReadProject)))
        assertTrue(!grant.covers(identity(ActionKind.ReadProject, account = ACCOUNT_B)))
        assertTrue(!grant.covers(identity(ActionKind.ReadProject, project = "outro")))
        assertTrue(!grant.covers(identity(ActionKind.ReadProject, project = null)))
    }

    @Test
    fun modeFromStoredFallsBackToSupervised() {
        assertEquals(AutonomyMode.Supervised, AutonomyMode.fromStored(null))
        assertEquals(AutonomyMode.Supervised, AutonomyMode.fromStored("???"))
        assertEquals(AutonomyMode.Supervised, AutonomyMode.fromStored("ADVANCED"))
        AutonomyMode.entries.forEach { assertEquals(it, AutonomyMode.fromStored(it.storageKey)) }
    }
}
