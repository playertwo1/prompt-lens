package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.core.ModeAnswers
import io.github.playertwo1.promptlens.core.ModeGoal
import io.github.playertwo1.promptlens.core.ModeHorizon
import io.github.playertwo1.promptlens.core.ModeNature
import io.github.playertwo1.promptlens.core.ModeSplit
import io.github.playertwo1.promptlens.core.SwarmTarget
import io.github.playertwo1.promptlens.core.WorkMode
import io.github.playertwo1.promptlens.core.recommendMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SwarmCollaborationTest {

    private val broadIndependentBuild = ModeAnswers(
        split = ModeSplit.Independent,
        nature = ModeNature.Broad,
        horizon = ModeHorizon.Hours,
        goalKind = ModeGoal.Build,
    )

    private val broadIndependentInvestigate = ModeAnswers(
        split = ModeSplit.Independent,
        nature = ModeNature.Broad,
        horizon = ModeHorizon.Hours,
        goalKind = ModeGoal.Investigate,
    )

    private val routineShort = ModeAnswers(
        split = ModeSplit.Coupled,
        nature = ModeNature.Routine,
        horizon = ModeHorizon.Minutes,
        goalKind = ModeGoal.Build,
    )

    private val frozenCsvContract = InterfaceContractExample(
        name = "csv-import",
        version = 1,
        requiredFields = listOf("fileVersion", "status", "invalidRows"),
        validInputSample = "id,email\n1,a@example.com",
        expectedValidOutput = """{"fileVersion":1,"status":"valid","invalidRows":[]}""",
        invalidInputSample = "id,email\n1,invalido",
        expectedInvalidOutput = """{"fileVersion":1,"status":"invalid","invalidRows":[2]}""",
        frozen = true,
    )

    private val syntheticSeat = SwarmSeat(
        account = syntheticPilotAccount(),
        modelId = "synthetic-model",
        accountName = "Synthetic",
        modelName = "Synthetic Model",
    )

    // --- C5.1: Conselheiro estendido ---

    @Test
    fun preservesBaseAdvisorAndSingleAgentRecommendation() {
        val base = recommendMode(routineShort)
        val extended = SwarmCollaborationAdvisor.recommend(CollaborationAdviceInput(answers = routineShort))

        assertEquals(base, extended.baseAdvice)
        assertEquals(WorkMode.SingleAgent, extended.recommendedMode)
        assertEquals(WorkMode.SingleAgent, extended.alternativePreserved)
        assertFalse(extended.manualOverrideApplied)
        assertNull(extended.recommendedProfile)
        assertTrue(extended.profileOptIn)
        assertEquals(PilotDecisionStatus.OptInPilotNotRun, extended.pilotStatus)
        assertTrue(extended.strategyIndependentOfTarget)
    }

    @Test
    fun preservesManualChoiceWithInformationalWarnings() {
        val unsupported = TargetDelegationCapability(
            status = TargetSupportStatus.Unavailable,
            supportsDelegation = false,
            note = "sem suporte neste destino",
        )
        val advice = SwarmCollaborationAdvisor.recommend(
            CollaborationAdviceInput(
                answers = routineShort,
                budgetTier = BudgetTier.Tight,
                target = SwarmTarget.ClaudeAgentTeams,
                targetCapability = unsupported,
                manualOverride = WorkMode.Teamwork,
            ),
        )

        assertEquals(WorkMode.Teamwork, advice.recommendedMode)
        assertTrue(advice.manualOverrideApplied)
        assertTrue(CollaborationReason.ManualOverridePreserved in advice.reasons)
        assertTrue(advice.warnings.any { it.contains("suporte a delegação") })
        assertTrue(advice.warnings.any { it.contains("orçamento apertado") })
    }

    @Test
    fun tieAndTightBudgetAndUnsupportedTargetFavorSingleAgent() {
        val tieAdvice = SwarmCollaborationAdvisor.recommend(
            CollaborationAdviceInput(
                answers = broadIndependentBuild,
                hasDeliveryDependency = true,
                tie = true,
            ),
        )
        assertEquals(WorkMode.SingleAgent, tieAdvice.recommendedMode)
        assertNull(tieAdvice.recommendedProfile)
        assertTrue(CollaborationReason.TieFavorsSimple in tieAdvice.reasons)

        val tightAdvice = SwarmCollaborationAdvisor.recommend(
            CollaborationAdviceInput(
                answers = broadIndependentBuild,
                hasDeliveryDependency = true,
                budgetTier = BudgetTier.Tight,
            ),
        )
        assertEquals(WorkMode.SingleAgent, tightAdvice.recommendedMode)
        assertNull(tightAdvice.recommendedProfile)
        assertTrue(CollaborationReason.BudgetConstraintFavorsSimple in tightAdvice.reasons)

        val unsupportedAdvice = SwarmCollaborationAdvisor.recommend(
            CollaborationAdviceInput(
                answers = broadIndependentBuild,
                target = SwarmTarget.ClaudeAgentTeams,
                targetCapability = TargetDelegationCapability(
                    status = TargetSupportStatus.Unavailable,
                    supportsDelegation = false,
                    note = "desabilitado",
                ),
            ),
        )
        assertEquals(WorkMode.SingleAgent, unsupportedAdvice.recommendedMode)
        assertEquals(TargetSupportStatus.Unavailable, unsupportedAdvice.targetSupport)
        assertTrue(CollaborationReason.TargetUnsupportedFallback in unsupportedAdvice.reasons)
    }

    @Test
    fun suggestsInterfaceAgreementAndControlsSharedTaskList() {
        val withoutSharedList = SwarmCollaborationAdvisor.recommend(
            CollaborationAdviceInput(
                answers = broadIndependentBuild,
                hasDeliveryDependency = true,
                needsDirectPeerChat = true,
                target = SwarmTarget.ClaudeSubagents,
                supportsSharedTaskList = false,
            ),
        )
        assertEquals(WorkMode.SwarmParallelImpl, withoutSharedList.recommendedMode)
        assertEquals(CollaborationProfile.InterfaceAgreement, withoutSharedList.recommendedProfile)
        assertFalse(withoutSharedList.useSharedTaskList)
        assertTrue(CollaborationReason.CoordinatorCentralizesTransfer in withoutSharedList.reasons)

        val withSharedList = SwarmCollaborationAdvisor.recommend(
            CollaborationAdviceInput(
                answers = broadIndependentBuild,
                hasDeliveryDependency = true,
                needsDirectPeerChat = true,
                target = SwarmTarget.ClaudeAgentTeams,
                supportsSharedTaskList = true,
            ),
        )
        assertTrue(withSharedList.useSharedTaskList)
        assertFalse(CollaborationReason.CoordinatorCentralizesTransfer in withSharedList.reasons)
    }

    @Test
    fun suggestsVersionReconciliationForInvestigation() {
        val advice = SwarmCollaborationAdvisor.recommend(
            CollaborationAdviceInput(
                answers = broadIndependentInvestigate,
                target = SwarmTarget.CodexSubagents,
            ),
        )
        assertEquals(WorkMode.SwarmInvestigation, advice.recommendedMode)
        assertEquals(CollaborationProfile.VersionReconciliation, advice.recommendedProfile)
        assertEquals(PilotDecisionStatus.OptInPilotNotRun, advice.pilotStatus)
    }

    // --- C5.2: Piloto 1 — Acordo de interface ---

    @Test
    fun interfaceAgreementBuildsValidParallelAndTeamworkPlans() {
        for (mode in listOf(SwarmMode.Parallel, SwarmMode.Teamwork)) {
            val result = InterfaceAgreementPilot.buildAndValidate(
                InterfaceAgreementSpec(
                    planId = "pilot-ia-${mode.wireName}",
                    goal = "Importar CSV com validação e prévia",
                    mode = mode,
                    leaderId = "lider",
                    peerIds = listOf("validador", "previa"),
                    verifierId = "verificador",
                    contract = frozenCsvContract,
                    target = SwarmTarget.ClaudeSubagents,
                    supportsSharedTaskList = false,
                    seat = syntheticSeat,
                ),
            )
            assertTrue(result.issues.joinToString(), result.valid)
            assertFalse(result.useSharedTaskList)
            assertEquals("coordinator_centralized", result.coordinationMode)
            val plan = requireNotNull(result.plan)
            assertEquals(4, plan.tasks.size)
            assertTrue(validatePlan(plan).isEmpty())
        }
    }

    @Test
    fun interfaceAgreementEnablesSharedTaskListOnlyWhenSupported() {
        val enabled = InterfaceAgreementPilot.buildAndValidate(
            InterfaceAgreementSpec(
                planId = "pilot-ia-shared",
                goal = "Importar CSV",
                mode = SwarmMode.Parallel,
                leaderId = "lider",
                peerIds = listOf("p1", "p2"),
                verifierId = "verificador",
                contract = frozenCsvContract,
                target = SwarmTarget.ClaudeAgentTeams,
                supportsSharedTaskList = true,
                seat = syntheticSeat,
            ),
        )
        assertTrue(enabled.useSharedTaskList)
        assertEquals("shared_task_list", enabled.coordinationMode)

        val blocked = InterfaceAgreementPilot.buildAndValidate(
            InterfaceAgreementSpec(
                planId = "pilot-ia-blocked",
                goal = "Importar CSV",
                mode = SwarmMode.Parallel,
                leaderId = "lider",
                peerIds = listOf("p1", "p2"),
                verifierId = "verificador",
                contract = frozenCsvContract,
                target = SwarmTarget.ClaudeAgentTeams,
                targetCapability = TargetDelegationCapability(
                    status = TargetSupportStatus.Unavailable,
                    supportsDelegation = false,
                    note = "indisponível",
                ),
                supportsSharedTaskList = true,
                seat = syntheticSeat,
            ),
        )
        assertFalse(blocked.useSharedTaskList)
        assertEquals("coordinator_centralized", blocked.coordinationMode)
    }

    @Test
    fun interfaceAgreementRejectsUnfrozenOrInvalidSetup() {
        val unfrozen = frozenCsvContract.copy(frozen = false, invalidInputSample = "")
        val result = InterfaceAgreementPilot.buildAndValidate(
            InterfaceAgreementSpec(
                planId = "pilot-ia-invalid",
                goal = "Importar CSV",
                mode = SwarmMode.Boost,
                leaderId = "lider",
                peerIds = listOf("lider"),
                verifierId = "verificador",
                contract = unfrozen,
                target = SwarmTarget.Antigravity,
                seat = syntheticSeat,
            ),
        )
        assertFalse(result.valid)
        assertNull(result.plan)
        assertTrue(result.issues.any { it.contains("parallel") })
        assertTrue(result.issues.any { it.contains("dois pares") })
        assertTrue(result.issues.any { it.contains("distintos") })
        assertTrue(result.issues.any { it.contains("congelado") })
        assertTrue(result.issues.any { it.contains("inválida") })
    }

    @Test
    fun detectsIncompatibleContractChanges() {
        val compatible = InterfaceAgreementPilot.detectIncompatibleContractChange(
            baseline = frozenCsvContract,
            candidate = frozenCsvContract.copy(
                version = 2,
                requiredFields = frozenCsvContract.requiredFields + "warnings",
            ),
        )
        assertTrue(compatible.isEmpty())

        val breaking = InterfaceAgreementPilot.detectIncompatibleContractChange(
            baseline = frozenCsvContract,
            candidate = frozenCsvContract.copy(
                version = 1,
                requiredFields = listOf("fileVersion", "status"),
                expectedInvalidOutput = "",
            ),
        )
        assertTrue(breaking.any { it is ContractBreakingChange.FieldRemoved && it.field == "invalidRows" })
        assertTrue(breaking.any { it is ContractBreakingChange.SampleCleared && it.sampleName == "expectedInvalidOutput" })
        assertTrue(breaking.any { it is ContractBreakingChange.VersionRegressedOrUnchanged })
        assertTrue(breaking.any { it is ContractBreakingChange.SilentSampleMutation })
    }

    // --- C5.3: Piloto 2 — Reconciliação sobre versão fixa ---

    @Test
    fun reconciliationReopensOnlyAffectedConclusionsAndPreservesR12() {
        val result = VersionReconciliationPilot.reconcile(
            artifactId = "spec-csv",
            artifactVersion = 2,
            authorTaskId = "autor",
            verifierTaskIds = listOf("verificador-1", "verificador-2"),
            returnedVerifierIds = setOf("verificador-1", "verificador-2"),
            objections = listOf(
                ReconciliationObjection(
                    id = "obj-1",
                    authorTaskId = "autor",
                    verifierTaskId = "verificador-1",
                    artifactId = "spec-csv",
                    artifactVersion = 2,
                    criterion = "Linha inválida deve reportar índice 1-based",
                    evidence = "Saída retornou índice 0-based no caso inválido",
                    affectedConclusionIds = listOf("c2"),
                    classification = ObjectionClassification.Confirmed,
                ),
                ReconciliationObjection(
                    id = "obj-2",
                    authorTaskId = "autor",
                    verifierTaskId = "verificador-2",
                    artifactId = "spec-csv",
                    artifactVersion = 2,
                    criterion = "Cabeçalho UTF-8",
                    evidence = "Entrada válida processada sem erro",
                    affectedConclusionIds = listOf("c1"),
                    classification = ObjectionClassification.Refuted,
                ),
            ),
            allConclusionIds = setOf("c1", "c2", "c3"),
        )

        assertEquals(ReconciliationStatus.Reopened, result.status)
        assertTrue(result.missingReturns.isEmpty())
        assertTrue(result.rejectedObjectionIssues.isEmpty())
        assertEquals(setOf("c2"), result.reopenedConclusionIds)
        assertEquals(setOf("c1", "c3"), result.preservedConclusionIds)
        assertFalse(result.r12GenericReviewScopeExpanded)
    }

    @Test
    fun reconciliationMarksMissingReturnAsNotRunNeverApproved() {
        val result = VersionReconciliationPilot.reconcile(
            artifactId = "spec-csv",
            artifactVersion = 2,
            authorTaskId = "autor",
            verifierTaskIds = listOf("verificador-1", "verificador-2"),
            returnedVerifierIds = setOf("verificador-1"),
            objections = emptyList(),
            allConclusionIds = setOf("c1", "c2"),
        )

        assertEquals(ReconciliationStatus.NotRun, result.status)
        assertEquals(1, result.missingReturns.size)
        assertEquals("verificador-2", result.missingReturns.first().verifierTaskId)
        assertEquals(EvaluationStatus.NotRun, result.missingReturns.first().status)
    }

    @Test
    fun reconciliationRejectsSelfReviewMissingEvidenceAndWrongVersion() {
        val result = VersionReconciliationPilot.reconcile(
            artifactId = "spec-csv",
            artifactVersion = 2,
            authorTaskId = "autor",
            verifierTaskIds = listOf("autor", "verificador-1"),
            returnedVerifierIds = setOf("autor", "verificador-1"),
            objections = listOf(
                ReconciliationObjection(
                    id = "o-self",
                    authorTaskId = "autor",
                    verifierTaskId = "autor",
                    artifactId = "spec-csv",
                    artifactVersion = 2,
                    criterion = "c",
                    evidence = "e",
                    affectedConclusionIds = listOf("c1"),
                    classification = ObjectionClassification.Confirmed,
                ),
                ReconciliationObjection(
                    id = "o-no-ev",
                    authorTaskId = "autor",
                    verifierTaskId = "verificador-1",
                    artifactId = "spec-csv",
                    artifactVersion = 2,
                    criterion = "c",
                    evidence = "",
                    affectedConclusionIds = listOf("c1"),
                    classification = ObjectionClassification.Confirmed,
                ),
                ReconciliationObjection(
                    id = "o-ver",
                    authorTaskId = "autor",
                    verifierTaskId = "verificador-1",
                    artifactId = "spec-csv",
                    artifactVersion = 1,
                    criterion = "c",
                    evidence = "e",
                    affectedConclusionIds = listOf("c2"),
                    classification = ObjectionClassification.Confirmed,
                ),
            ),
            allConclusionIds = setOf("c1", "c2"),
        )

        assertEquals(ReconciliationStatus.NeedsEvidence, result.status)
        assertTrue(result.reopenedConclusionIds.isEmpty())
        assertTrue(result.rejectedObjectionIssues.any { it.contains("próprio verificador") })
        assertTrue(result.rejectedObjectionIssues.any { it.contains("o-no-ev") && it.contains("evidência") })
        assertTrue(result.rejectedObjectionIssues.any { it.contains("o-ver") && it.contains("v1") })
    }

    // --- C5.4, C5.5 & C5.6: Comparação local, matriz de destinos e CPC5 ---

    @Test
    fun comparesProfilesOnSameRequestAndVersionWithNotRunExternalProof() {
        val entries = listOf(
            PilotComparisonEntry(
                profileId = "single_agent",
                requestId = "req-csv-01",
                planVersion = 1,
                taskCount = 1,
                estimatedCalls = 1,
                repeatedContextUnits = 0,
                coverageCount = 3,
                criticalFailures = 0,
                conflictsDetected = 0,
                attempts = 1,
            ),
            PilotComparisonEntry(
                profileId = "simple_delegation",
                requestId = "req-csv-01",
                planVersion = 1,
                taskCount = 2,
                estimatedCalls = 2,
                repeatedContextUnits = 1,
                coverageCount = 3,
                criticalFailures = 0,
                conflictsDetected = 0,
                attempts = 1,
            ),
            PilotComparisonEntry(
                profileId = "interface_agreement",
                requestId = "req-csv-01",
                planVersion = 1,
                taskCount = 4,
                estimatedCalls = 4,
                repeatedContextUnits = 3,
                coverageCount = 3,
                criticalFailures = 0,
                conflictsDetected = 1,
                attempts = 1,
            ),
            PilotComparisonEntry(
                profileId = "version_reconciliation",
                requestId = "req-csv-01",
                planVersion = 1,
                taskCount = 3,
                estimatedCalls = 3,
                repeatedContextUnits = 2,
                coverageCount = 3,
                criticalFailures = 0,
                conflictsDetected = 1,
                attempts = 1,
            ),
        )

        entries.forEach {
            assertEquals(EvaluationStatus.NotRun, it.blindTextEvaluation)
            assertEquals(EvaluationStatus.NotRun, it.destinationExecution)
            assertEquals(EvaluationStatus.NotRun, it.durationStatus)
            assertEquals(EvaluationStatus.NotRun, it.costStatus)
        }

        val report = CollaborationEvaluator.compare(entries)
        assertFalse(report.promotedAny)
        assertEquals(
            PilotDecisionStatus.Promoted,
            report.verdicts.first { it.profileId == "single_agent" }.decision,
        )
        listOf("simple_delegation", "interface_agreement", "version_reconciliation").forEach { id ->
            assertEquals(
                PilotDecisionStatus.OptInPilotNotRun,
                report.verdicts.first { it.profileId == id }.decision,
            )
        }
    }

    @Test(expected = IllegalArgumentException::class)
    fun rejectsComparisonWithMismatchedVersion() {
        CollaborationEvaluator.compare(
            listOf(
                PilotComparisonEntry("single_agent", "req-1", 1, 1, 1, 0, 1, 0, 0, 1),
                PilotComparisonEntry("interface_agreement", "req-1", 2, 4, 4, 3, 1, 0, 0, 1),
            ),
        )
    }

    @Test
    fun versionedTargetMatrixIsReadOnlyAndMarksExternalExecutionNotRun() {
        val matrix = CollaborationEvaluator.versionedTargetMatrix()
        assertEquals(SwarmTarget.entries.size, matrix.size)
        matrix.forEach { row ->
            assertEquals(EvaluationStatus.NotRun, row.externalExecution)
            assertFalse(row.sharedTaskListConfirmed)
            assertTrue(row.source.isNotBlank())
        }
    }
}
