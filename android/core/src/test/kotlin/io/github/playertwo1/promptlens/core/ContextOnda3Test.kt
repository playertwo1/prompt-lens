package io.github.playertwo1.promptlens.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ContextOnda3Test {
    @Test
    fun cps19SelecionaLoginETesteExcluiPagamentoESinalizaLacunaSemExporCache() {
        val secretCache = "CONTEUDO_EM_CACHE_NAO_DEVE_VAZAR"
        val login = ContextSource(
            id = "src-login",
            path = "src/auth/LoginService.kt",
            kind = ContextSourceKind.CODE,
            revision = "rev-100",
            tags = setOf("login", "auth"),
            dependencies = setOf("test-shared"),
            topic = "login-timeout",
            claim = "timeout=30s",
            contentSizeBytes = 1_200,
            cachedContent = "class LoginService",
        )
        val sharedTest = ContextSource(
            id = "test-shared",
            path = "test/auth/SharedAuthTest.kt",
            kind = ContextSourceKind.TEST,
            revision = "rev-100",
            tags = setOf("auth"),
            contentSizeBytes = 800,
            cachedContent = secretCache,
        )
        val payment = ContextSource(
            id = "src-payment",
            path = "src/billing/PaymentGateway.kt",
            kind = ContextSourceKind.CODE,
            revision = "rev-100",
            tags = setOf("billing", "pagamento"),
            contentSizeBytes = 4_000,
            cachedContent = "class PaymentGateway",
        )
        val conflictRule = ContextSource(
            id = "rule-login",
            path = "docs/rules/login.md",
            kind = ContextSourceKind.RULE,
            revision = "rev-090",
            tags = setOf("login"),
            topic = "login-timeout",
            claim = "timeout=15s",
            contentSizeBytes = 400,
            cachedContent = "timeout=15s",
        )

        val map = ContextMap()
            .upsert(login)
            .upsert(sharedTest)
            .upsert(payment)
            .upsert(conflictRule)

        val initial = selectContextForTask(map, TaskContextQuery("Corrigir erro no fluxo de login"))
        assertEquals(setOf("src-login", "test-shared", "rule-login"), initial.included.map { it.id }.toSet())
        assertEquals(listOf("src-payment"), initial.excluded.map { it.id })
        assertTrue(initial.gaps.isEmpty())
        assertEquals(1, initial.conflicts.size)
        assertEquals("login-timeout", initial.conflicts.first().topic)
        assertEquals(2_400, initial.sizeMetrics.selectedBytes)
        assertEquals(6_400, initial.sizeMetrics.fullContextBytes)
        assertEquals(4_000, initial.sizeMetrics.savedBytes)
        assertTrue(initial.sizeMetrics.reductionPercent > 50)

        // Retira permissão do teste compartilhado: deve virar lacuna e nunca expor cachedContent.
        val revokedMap = map.updateAccess("test-shared", SourceAccess.PERMISSION_DENIED)
        val afterRevoke = selectContextForTask(revokedMap, TaskContextQuery("Corrigir erro no fluxo de login"))
        assertFalse(afterRevoke.included.any { it.id == "test-shared" })
        assertEquals(1, afterRevoke.gaps.size)
        assertEquals("test-shared", afterRevoke.gaps.first().sourceId)
        assertEquals(SourceAccess.PERMISSION_DENIED, afterRevoke.gaps.first().access)
        assertFalse(afterRevoke.toString().contains(secretCache))

        // Edição manual do mapa: remover regra e fixar pagamento.
        val edited = revokedMap.exclude("rule-login").pin("src-payment")
        val afterEdit = selectContextForTask(edited, TaskContextQuery("Corrigir erro no fluxo de login"))
        assertEquals(setOf("src-login", "src-payment"), afterEdit.included.map { it.id }.toSet())
        assertTrue(afterEdit.conflicts.isEmpty())
    }

    @Test
    fun cps20IsolaProjetosAExpiraTemporarioDesativaDecisaoESemPromoverSessao() {
        val globalPref = KnowledgeItem(
            id = "global-lang",
            topic = "idioma",
            content = "pt-BR",
            scope = KnowledgeScope.GLOBAL,
            origin = "user-pref",
            createdAtEpochMs = 100L,
        )
        val projectAConvention = KnowledgeItem(
            id = "proj-a-style",
            topic = "estilo-api",
            content = "REST",
            scope = KnowledgeScope.PROJECT,
            origin = "repo-a/rules.md",
            createdAtEpochMs = 200L,
            projectId = "A",
        )
        val projectBConvention = KnowledgeItem(
            id = "proj-b-style",
            topic = "estilo-api",
            content = "GraphQL",
            scope = KnowledgeScope.PROJECT,
            origin = "repo-b/rules.md",
            createdAtEpochMs = 200L,
            projectId = "B",
        )
        val tempLogA = KnowledgeItem(
            id = "temp-log-a",
            topic = "log-depuracao",
            content = "stacktrace temporario de A",
            scope = KnowledgeScope.TEMPORARY,
            origin = "session-a",
            createdAtEpochMs = 500L,
            projectId = "A",
            expiresAtEpochMs = 1_000L,
        )
        val runOverrideA = KnowledgeItem(
            id = "run-override-a",
            topic = "estilo-api",
            content = "gRPC somente nesta execução",
            scope = KnowledgeScope.RUN,
            origin = "session-order",
            createdAtEpochMs = 600L,
            projectId = "A",
            runId = "run-1",
        )

        val store = KnowledgeStore()
            .upsert(globalPref)
            .upsert(projectAConvention)
            .upsert(projectBConvention)
            .upsert(tempLogA)
            .upsert(runOverrideA)

        // Projeto B não vê convenção de A nem log temporário de A (mesmo antes de expirar).
        val previewB = store.preview(ValidityQuery(projectId = "B", nowEpochMs = 700L))
        assertEquals("GraphQL", previewB.resolvedByTopic["estilo-api"]?.content)
        assertNull(previewB.resolvedByTopic["log-depuracao"])
        assertTrue("temp-log-a" in previewB.isolatedOutIds)
        assertTrue("proj-a-style" in previewB.isolatedOutIds)

        // Projeto A na run-1 antes de expirar vê log temporário e conflito resolvido pela sessão sem promover.
        val previewARun1 = store.preview(ValidityQuery(projectId = "A", runId = "run-1", nowEpochMs = 700L))
        assertNotNull(previewARun1.resolvedByTopic["log-depuracao"])
        assertEquals("run-override-a", previewARun1.resolvedByTopic["estilo-api"]?.id)
        assertEquals(1, previewARun1.conflicts.size)
        assertTrue(previewARun1.conflicts.first().sessionOnlyOverride)
        assertEquals(KnowledgeScope.RUN, store.items.first { it.id == "run-override-a" }.scope)

        // Em outra execução (run-2) após expirar o temporário, volta a regra permanente de A e o log some.
        val previewARun2Expired = store.preview(ValidityQuery(projectId = "A", runId = "run-2", nowEpochMs = 1_000L))
        assertEquals("REST", previewARun2Expired.resolvedByTopic["estilo-api"]?.content)
        assertNull(previewARun2Expired.resolvedByTopic["log-depuracao"])
        assertTrue("temp-log-a" in previewARun2Expired.expiredIds)

        // Desativar a decisão de A retira imediatamente sua influência na próxima prévia.
        val afterDeactivate = store.deactivate("proj-a-style")
            .preview(ValidityQuery(projectId = "A", runId = "run-2", nowEpochMs = 1_000L))
        assertNull(afterDeactivate.resolvedByTopic["estilo-api"])
        assertTrue("proj-a-style" in afterDeactivate.inactiveIds)

        // Remover definitivamente retira o registro do store.
        val afterRemove = store.remove("proj-a-style")
        assertFalse(afterRemove.items.any { it.id == "proj-a-style" })
    }

    @Test
    fun temporarioNaoSobrescreveRegraPermanenteNemDeExecucao() {
        val globalRule = KnowledgeItem(
            id = "global-rule",
            topic = "formato-saida",
            content = "JSON estruturado",
            scope = KnowledgeScope.GLOBAL,
            origin = "user-pref",
            createdAtEpochMs = 100L,
        )
        val projectRule = KnowledgeItem(
            id = "project-rule",
            topic = "formato-saida",
            content = "Markdown conciso",
            scope = KnowledgeScope.PROJECT,
            origin = "repo/rules.md",
            createdAtEpochMs = 200L,
            projectId = "A",
        )
        val tempNote = KnowledgeItem(
            id = "temp-note",
            topic = "formato-saida",
            content = "Rascunho temporário",
            scope = KnowledgeScope.TEMPORARY,
            origin = "session",
            createdAtEpochMs = 900L,
            projectId = "A",
            expiresAtEpochMs = 2_000L,
        )

        val preview = KnowledgeStore()
            .upsert(globalRule)
            .upsert(projectRule)
            .upsert(tempNote)
            .preview(ValidityQuery(projectId = "A", nowEpochMs = 1_000L))

        assertEquals(0, KnowledgeScope.TEMPORARY.priority)
        assertEquals("project-rule", preview.resolvedByTopic["formato-saida"]?.id)
        assertEquals(KnowledgeScope.PROJECT, preview.resolvedByTopic["formato-saida"]?.scope)
        val conflict = preview.conflicts.single()
        assertEquals("project-rule", conflict.winnerId)
        assertFalse(conflict.sessionOnlyOverride)
        assertTrue("temp-note" in conflict.overriddenIds)
    }

    @Test
    fun cps21RedigeSegredosReconferindoRevisaoEProvasEBloqueiaDespachoDuplicado() {
        val rawToken = "ghp_1234567890abcdefghij1234567890abcd"
        val pkg = HandoffPackage(
            goal = "Concluir migração de login sem usar token $rawToken",
            stopPoint = "Após suíte unitária verde; falta integração (token $rawToken)",
            limits = listOf("Não alterar módulo de pagamento"),
            decisions = listOf("Manter contrato atual de sessão"),
            revision = "abc1234",
            paths = listOf("src/auth/LoginService.kt", "test/auth/LoginTest.kt"),
            proofs = listOf(
                HandoffProof("proof-unit", "Suite unitária executada", "abc1234", "test/auth/LoginTest.kt"),
                HandoffProof("proof-lint", "Detekt limpo", "abc1234"),
            ),
            conclusions = listOf(
                HandoffConclusion(
                    id = "conc-tests",
                    statement = "Login validado pela suíte unitária",
                    requiredRevision = "abc1234",
                    requiredProofIds = setOf("proof-unit"),
                ),
                HandoffConclusion(
                    id = "conc-lint",
                    statement = "Análise estática limpa",
                    requiredRevision = "abc1234",
                    requiredProofIds = setOf("proof-lint"),
                ),
            ),
            pendingItems = listOf("Validar fluxo no emulador"),
            blockers = emptyList(),
            nextAuthorizedAction = "Executar suíte de integração",
            nextActionId = "act-integration",
            dispatches = listOf(
                DispatchRecord("act-pr-comment", "Publicar comentário", DispatchStatus.UNCERTAIN),
                DispatchRecord("act-notify", "Notificar equipe", DispatchStatus.SENT),
            ),
        )

        val exported = exportHandoffPackage(pkg)
        assertTrue(exported.redactedCount >= 2)
        assertFalse(exported.sanitizedPackage.goal.contains(rawToken))
        assertFalse(exported.sanitizedPackage.stopPoint.contains(rawToken))
        assertTrue(exported.omittedLabels.isNotEmpty())

        // Retomada fiel no mesmo estado: conclusões válidas e próxima ação autorizada.
        val matchingState = HandoffWorkspaceState(
            currentRevision = "abc1234",
            existingPaths = setOf("src/auth/LoginService.kt", "test/auth/LoginTest.kt"),
            availableProofIds = setOf("proof-unit", "proof-lint"),
        )
        val okResume = resumeFromHandoff(exported.sanitizedPackage, matchingState)
        assertEquals(exported.sanitizedPackage.stopPoint, okResume.stopPoint)
        assertTrue(okResume.revisionMatches)
        assertTrue(okResume.missingPaths.isEmpty())
        assertTrue(okResume.conclusions.all { it.validity == ConclusionValidity.VALID })
        assertTrue(okResume.canExecuteNextAction)
        assertEquals(2, okResume.blockedDispatches.size)
        assertFalse(checkDispatchAllowed(exported.sanitizedPackage, "act-pr-comment").allowed)
        assertFalse(checkDispatchAllowed(exported.sanitizedPackage, "act-notify").allowed)
        assertTrue(checkDispatchAllowed(exported.sanitizedPackage, "act-integration").allowed)

        // Alterar revisão e retirar uma prova: invalida conclusões divergentes.
        val driftedState = HandoffWorkspaceState(
            currentRevision = "def5678",
            existingPaths = setOf("src/auth/LoginService.kt"),
            availableProofIds = setOf("proof-lint"),
        )
        val driftedResume = resumeFromHandoff(exported.sanitizedPackage, driftedState)
        assertFalse(driftedResume.revisionMatches)
        assertEquals(listOf("test/auth/LoginTest.kt"), driftedResume.missingPaths)
        assertEquals(listOf("proof-unit"), driftedResume.missingProofIds)
        val concTests = driftedResume.conclusions.first { it.conclusion.id == "conc-tests" }
        assertEquals(ConclusionValidity.NEEDS_VERIFICATION, concTests.validity)
        assertEquals(2, concTests.reasons.size)

        // Se a próxima ação apontar para um despacho incerto, não pode executar de novo.
        val duplicatePkg = exported.sanitizedPackage.copy(nextActionId = "act-pr-comment")
        val dupResume = resumeFromHandoff(duplicatePkg, matchingState)
        assertFalse(dupResume.canExecuteNextAction)
    }

    @Test
    fun cps22DetectaQuebradaVersaoDuplicataPreservaHistoricoEDistingueFaltaDeAcesso() {
        val docs = listOf(
            AuditedDocument(
                id = "doc-broken",
                path = "docs/guia-login.md",
                contentHash = "hash-1",
                referencedPaths = listOf("src/removed.kt", "src/restricted.kt"),
                citedVersion = "2.0.0",
                updatedAtEpochMs = 100L,
            ),
            AuditedDocument(
                id = "doc-old-ver",
                path = "docs/contrato-api.md",
                contentHash = "hash-2",
                citedVersion = "1.4.0",
                updatedAtEpochMs = 150L,
            ),
            AuditedDocument(
                id = "doc-dup-a",
                path = "docs/regras-a.md",
                contentHash = "hash-dup",
                citedVersion = "2.0.0",
                updatedAtEpochMs = 100L,
            ),
            AuditedDocument(
                id = "doc-dup-b",
                path = "docs/regras-b.md",
                contentHash = "hash-dup",
                citedVersion = "2.0.0",
                updatedAtEpochMs = 200L,
            ),
            AuditedDocument(
                id = "doc-historical",
                path = "docs/historico/decisao-2024.md",
                contentHash = "hash-dup",
                referencedPaths = listOf("src/legacy-removed.kt"),
                citedVersion = "0.9.0",
                updatedAtEpochMs = 50L,
                historical = true,
            ),
        )
        val snapshotBefore = docs.toList()
        val env = AuditEnvironment(
            currentVersion = "2.0.0",
            pathStatuses = mapOf(
                "src/removed.kt" to AuditPathStatus.REMOVED,
                "src/restricted.kt" to AuditPathStatus.ACCESS_DENIED,
            ),
        )

        val report = auditDocumentation(docs, env)
        assertTrue(report.readOnly)
        assertEquals(snapshotBefore, docs)
        assertEquals(listOf("doc-historical"), report.preservedHistoricalIds)

        // Documento histórico não aparece em nenhum achado.
        assertTrue(report.findings.none { "doc-historical" in it.documentIds })

        // Aponta referência quebrada, versão divergente, duplicata e separa falta de acesso.
        val kinds = report.findings.map { it.kind }.toSet()
        assertTrue(AuditFindingKind.BROKEN_REFERENCE in kinds)
        assertTrue(AuditFindingKind.VERSION_MISMATCH in kinds)
        assertTrue(AuditFindingKind.DUPLICATE in kinds)
        assertTrue(AuditFindingKind.ACCESS_GAP in kinds)

        val broken = report.findings.first { it.kind == AuditFindingKind.BROKEN_REFERENCE }
        assertTrue("src/removed.kt" in broken.paths)
        assertFalse("src/restricted.kt" in broken.paths)

        assertEquals(1, report.accessGaps.size)
        assertTrue("src/restricted.kt" in report.accessGaps.first().paths)

        val duplicate = report.findings.first { it.kind == AuditFindingKind.DUPLICATE }
        assertEquals(listOf("doc-dup-a", "doc-dup-b"), duplicate.documentIds)

        // Priorização: HIGH vem antes de MEDIUM que vem antes de LOW.
        val ranks = report.findings.map { it.severity.rank }
        assertEquals(ranks.sorted(), ranks)
    }
}
