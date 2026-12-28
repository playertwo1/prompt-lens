package io.github.playertwo1.promptlens.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ContextOnda4Test {
    private val sampleStorage = ArchComponent(
        id = "store-room",
        name = "LocalRoomStore",
        path = "android/app/src/main/kotlin/storage/LocalRoomStore.kt",
        revision = "rev-250",
        domain = "storage",
        capabilities = setOf("kv-read", "kv-write", "local-transactions"),
        contracts = listOf("PromptStore"),
        callers = listOf("LibraryRepository"),
    )

    private val sampleComparison = ArchComparison(
        coupling = "Baixo",
        compatibility = "Compatível com schema atual",
        maintenanceCost = "Baixo",
        performance = "Suficiente (<5ms)",
        migration = "Nenhuma",
        rollback = "Trivial",
    )

    @Test
    fun cps25IdentificaComponenteReutilizavelEMigracaoEvitavelSemRefatorar() {
        val proposal = ArchProposal(
            id = "prop-second-store",
            name = "Segundo armazenamento SQLite paralelo",
            domain = "storage",
            requiredCapabilities = setOf("kv-read", "kv-write"),
            migrationDescription = "Migrar biblioteca de prompts para segundo banco",
            currentProfile = sampleComparison,
            proposedProfile = sampleComparison.copy(coupling = "Alto", migration = "Dupla escrita"),
            risks = listOf(
                ArchRisk(
                    title = "Divergência entre bancos",
                    consequence = "Prompts somem após reinício",
                    confirmationTest = "Testar gravação concorrente nos dois bancos",
                    decision = ArchDecision.KEEP,
                ),
            ),
            uncertainties = listOf("Volume futuro de anexos binários"),
        )

        val report = reviewArchitectureProposal(listOf(sampleStorage), proposal)
        assertTrue(report.readOnly)
        assertFalse(report.refactorStarted)
        assertEquals(ArchDecision.KEEP, report.decision)
        assertEquals(listOf("store-room"), report.reusableMatches.map { it.componentId })
        assertEquals(listOf("Migrar biblioteca de prompts para segundo banco"), report.avoidableMigrations)
        assertTrue(report.reuseLimits.isEmpty())
        assertEquals(listOf("store-room"), report.dependencyTraces.map { it.componentId })
        assertEquals(1, report.uncertainties.size)
    }

    @Test
    fun cps25ExplicaLimiteDoReusoQuandoRequisitoIncompativel() {
        val proposal = ArchProposal(
            id = "prop-fts-vector",
            name = "Armazenamento com busca vetorial nativa",
            domain = "storage",
            requiredCapabilities = setOf("kv-read", "vector-index"),
            migrationDescription = "Criar índice vetorial dedicado",
            currentProfile = sampleComparison,
            proposedProfile = sampleComparison.copy(maintenanceCost = "Médio"),
        )

        val report = reviewArchitectureProposal(listOf(sampleStorage), proposal)
        assertTrue(report.readOnly)
        assertFalse(report.refactorStarted)
        assertEquals(ArchDecision.ADJUST, report.decision)
        assertTrue(report.reusableMatches.isEmpty())
        assertTrue(report.avoidableMigrations.isEmpty())
        assertEquals(1, report.reuseLimits.size)
        assertEquals(setOf("vector-index"), report.reuseLimits.first().missingCapabilities)
        assertTrue(report.reuseLimits.first().reason.contains("vector-index"))
    }

    @Test
    fun cps27CobrePerdaDeConexaoERemoveRiscoSemDependenciaESemProbabilidadeInventada() {
        val netDep = PlanDependency(id = "sync-api", name = "API de sincronização", kind = "network")
        val planWithNet = PreMortemPlan(
            id = "plan-sync",
            goal = "Sincronizar atalhos entre aparelhos",
            successCriteria = listOf("Atalhos sincronizam sem perda"),
            dependencies = listOf(netDep),
            observedDefects = listOf(
                ObservedDefect("def-1", "Duplicação já observada em timeout", "log-2026-12-28"),
            ),
        )

        val withNet = runPreMortem(planWithNet)
        assertFalse(withNet.hasInventedProbabilities)
        assertFalse(withNet.planExecuted)
        assertEquals(PreMortemDecision.ADJUST, withNet.decision)
        assertEquals(1, withNet.routedObservedDefects.size)
        assertEquals("S14", withNet.routedObservedDefects.first().routedToSlice)

        val netRisk = withNet.risks.first { it.requiredDependencyId == "sync-api" }
        assertTrue(netRisk.earlySignal.isNotBlank())
        assertTrue(netRisk.verificationTest.isNotBlank())
        assertTrue(netRisk.recovery.isNotBlank())

        val withoutNet = runPreMortem(planWithNet.copy(dependencies = emptyList(), customRisks = listOf(netRisk)))
        assertTrue(withoutNet.risks.none { it.requiredDependencyId == "sync-api" })
        assertTrue(netRisk.id in withoutNet.removedDependencyRiskIds)
        assertFalse(withoutNet.hasInventedProbabilities)
    }

    @Test
    fun cps27ComparaHipotesesComObservacaoDiscriminante() {
        val hypotheses = listOf(
            HypothesisCandidate("h-cache", "Cache desatualizado", "falha some ao limpar cache"),
            HypothesisCandidate("h-parser", "Bug no parser", "falha persiste mesmo sem cache"),
        )
        val beforeObs = compareHypotheses(hypotheses, "Limpar cache e repetir entrada")
        assertTrue(beforeObs.requiresObservationBeforeFix)
        assertTrue(beforeObs.supportedHypothesisIds.isEmpty())

        val afterObs = compareHypotheses(
            candidates = hypotheses,
            discriminatingObservation = "Limpar cache e repetir entrada",
            observedResult = "Falha persiste mesmo sem cache",
        )
        assertFalse(afterObs.requiresObservationBeforeFix)
        assertEquals(listOf("h-parser"), afterObs.supportedHypothesisIds)
        assertEquals(listOf("h-cache"), afterObs.refutedHypothesisIds)
    }

    @Test
    fun cps29ProvaSoAndroidDeixaWindowsNotRunESaidaDuplicadaFalha() {
        val steps = defaultCoreJourneySteps()
        val androidAllPass = steps.map { step ->
            JourneyObservation(
                stepId = step.id,
                platform = JourneyPlatform.ANDROID,
                environment = "Android 15 · Pixel",
                observedOutcome = step.expectedOutcome,
                matchesExpected = true,
            )
        }

        val matrixOnlyAndroid = evaluateJourneyMatrix(
            journeyName = "Fluxo principal CPS29",
            steps = steps,
            platforms = listOf(JourneyPlatform.ANDROID, JourneyPlatform.WINDOWS),
            observations = androidAllPass,
        )
        assertFalse(matrixOnlyAndroid.executorCreated)
        assertEquals(JourneyStepStatus.PASS, matrixOnlyAndroid.platformSummary[JourneyPlatform.ANDROID])
        assertEquals(JourneyStepStatus.NOT_RUN, matrixOnlyAndroid.platformSummary[JourneyPlatform.WINDOWS])
        assertTrue(
            matrixOnlyAndroid.cells
                .filter { it.platform == JourneyPlatform.WINDOWS }
                .all { it.status == JourneyStepStatus.NOT_RUN && it.observed == null },
        )

        val duplicatedReturn = androidAllPass.map { obs ->
            if (obs.stepId == "return-to-origin") obs.copy(duplicateOutputDetected = true) else obs
        }
        val matrixDup = evaluateJourneyMatrix(
            journeyName = "Fluxo com saída duplicada",
            steps = steps,
            platforms = listOf(JourneyPlatform.ANDROID),
            observations = duplicatedReturn,
        )
        assertEquals(JourneyStepStatus.FAIL, matrixDup.platformSummary[JourneyPlatform.ANDROID])
        val returnCell = matrixDup.cells.first { it.stepId == "return-to-origin" }
        assertEquals(JourneyStepStatus.FAIL, returnCell.status)
        assertTrue(returnCell.failureReason.orEmpty().contains("duplicada"))
    }

    @Test
    fun cps30ClassificaEmOrdemEstritaComPlanoDeReversaoEZeroAcaoExterna() {
        val reqOk = RequirementTrace("REQ-1", "commit-1", RequirementProofState.PASSED)
        val reqFail = RequirementTrace("REQ-2", "commit-1", RequirementProofState.FAILED)
        val reqMissing = RequirementTrace("REQ-2", "commit-1", RequirementProofState.MISSING, required = true)
        val optCaveat = ReadinessCaveat("cav-1", "Emulador pendente como opcional", optional = true)
        val knownRollback = RollbackPlanInput(
            restorePoint = "tag v0.9.0",
            dataToPreserve = listOf("preferências do usuário"),
            authorizedAction = "git revert commit-1",
            postReturnCheck = "Executar :core:test",
        )

        val blocked = assessDeliveryReadiness(
            DeliveryReadinessInput("rel-1", listOf(reqOk, reqFail, reqMissing), listOf(optCaveat), knownRollback),
        )
        val insufficient = assessDeliveryReadiness(
            DeliveryReadinessInput("rel-1", listOf(reqOk, reqMissing), listOf(optCaveat), knownRollback),
        )
        val caveats = assessDeliveryReadiness(
            DeliveryReadinessInput("rel-1", listOf(reqOk), listOf(optCaveat), knownRollback),
        )
        val ready = assessDeliveryReadiness(
            DeliveryReadinessInput("rel-1", listOf(reqOk), emptyList(), knownRollback),
        )
        val unknownRollback = assessDeliveryReadiness(
            DeliveryReadinessInput("rel-1", listOf(reqOk), emptyList(), rollbackPlan = null),
        )

        assertEquals(ReadinessStatus.BLOCKED, blocked.status)
        assertEquals(ReadinessStatus.INSUFFICIENT_EVIDENCE, insufficient.status)
        assertEquals(ReadinessStatus.READY_WITH_CAVEATS, caveats.status)
        assertEquals(ReadinessStatus.READY, ready.status)
        assertTrue(ready.rollback.known)
        assertFalse(ready.rollback.executed)
        assertFalse(unknownRollback.rollback.known)
        assertNull(unknownRollback.rollback.restorePoint)
        assertTrue(unknownRollback.rollback.unknowns.isNotEmpty())
        assertTrue(
            listOf(blocked, insufficient, caveats, ready, unknownRollback).all {
                it.readOnly && it.externalActionsExecuted.isEmpty()
            },
        )
    }

    @Test
    fun s30CompatibilidadeNaoVerificadaGeraInsufficientEvidenceENaoBlocked() {
        val reqUncheckedCompat = RequirementTrace(
            requirementId = "REQ-COMPAT",
            changeRef = "commit-2",
            proofState = RequirementProofState.PASSED,
            compatibilityVerified = false,
        )
        val knownRollback = RollbackPlanInput(
            restorePoint = "tag v0.9.0",
            authorizedAction = "git revert commit-2",
            postReturnCheck = "Executar :core:test",
        )
        val report = assessDeliveryReadiness(
            DeliveryReadinessInput("rel-compat", listOf(reqUncheckedCompat), rollbackPlan = knownRollback),
        )
        assertEquals(ReadinessStatus.INSUFFICIENT_EVIDENCE, report.status)
        assertTrue(report.blockers.isEmpty())
        assertEquals(1, report.missingEvidence.size)
        assertTrue(report.missingEvidence.single().contains("REQ-COMPAT"))
    }
}
