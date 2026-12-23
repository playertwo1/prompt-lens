package io.github.playertwo1.promptlens.skills

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentAccount
import io.github.playertwo1.promptlens.agent.AgentAdapter
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentModel
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.Capability
import io.github.playertwo1.promptlens.agent.ChatMessage
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.ConnectResult
import io.github.playertwo1.promptlens.agent.DisconnectResult
import io.github.playertwo1.promptlens.agent.PrepareOutcome
import io.github.playertwo1.promptlens.agent.SendOutcome
import io.github.playertwo1.promptlens.agent.SessionStore
import io.github.playertwo1.promptlens.agent.history.Decoded
import io.github.playertwo1.promptlens.agent.history.HistoryStatus
import io.github.playertwo1.promptlens.agent.history.SessionCodec
import io.github.playertwo1.promptlens.agent.history.SessionHistory
import io.github.playertwo1.promptlens.agent.history.SessionRepository
import io.github.playertwo1.promptlens.core.Rule
import io.github.playertwo1.promptlens.core.applicableRules
import io.github.playertwo1.promptlens.core.projectScope
import io.github.playertwo1.promptlens.core.redactSecretsDetailed
import io.github.playertwo1.promptlens.editor.Attachment
import io.github.playertwo1.promptlens.editor.AttachmentKind
import io.github.playertwo1.promptlens.editor.Draft
import io.github.playertwo1.promptlens.editor.EditorMode
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.editor.ImproveState
import io.github.playertwo1.promptlens.editor.ImprovedText
import io.github.playertwo1.promptlens.editor.PayloadBuilder
import io.github.playertwo1.promptlens.editor.PayloadResult
import io.github.playertwo1.promptlens.editor.PreparedPayload
import io.github.playertwo1.promptlens.editor.PromptImprover
import io.github.playertwo1.promptlens.editor.ResultSource
import io.github.playertwo1.promptlens.library.LibraryFile
import java.io.File
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Testes da S15 (CPS15): registro único de origens para editor e conversa, projetos distintos,
 * nome reservado recusado, arquivo removido como indisponível, sem vazamento de caminho/credencial/corpo,
 * recálculo antes de enviar com zero chamadas quando muda, modo privado sem gravação e compatibilidade retroativa.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class InstructionOriginsTest {

    private class MemoryLibraryFile(initial: ByteArray? = null) : LibraryFile {
        var bytes: ByteArray? = initial
        override fun read(): ByteArray? = bytes
        override fun write(bytes: ByteArray) { this.bytes = bytes }
        override fun quarantine(): Boolean { bytes = null; return true }
    }

    private class CapturingAdapter : AgentAdapter {
        val accountRef = AccountRef("fake", "acc-1")
        override val providerId: String = "fake"
        override val displayName: String = "Fake"
        override val accounts: StateFlow<List<AgentAccount>> = MutableStateFlow(
            listOf(
                AgentAccount(
                    ref = accountRef,
                    displayName = "Conta Teste",
                    detail = null,
                    capabilities = setOf(Capability.Conversation, Capability.AttachText),
                    status = AccountStatus.Ready,
                ),
            ),
        )
        val captured: MutableList<AgentRequest> = mutableListOf()

        override suspend fun connect(reauth: AccountRef?, openBrowser: (String) -> Unit): ConnectResult =
            ConnectResult.Connected(accounts.value.first())

        override suspend fun disconnect(ref: AccountRef): DisconnectResult = DisconnectResult.Disconnected

        override suspend fun models(ref: AccountRef): List<AgentModel> = listOf(AgentModel("m1", "Modelo 1"))

        override fun send(request: AgentRequest): Flow<AgentEvent> = flow {
            captured += request
            emit(AgentEvent.Started)
            emit(AgentEvent.Completed("ok"))
        }
    }

    private class RecordingHistoryRepository : SessionRepository {
        val saved: MutableList<ChatSession> = mutableListOf()
        override fun open(): HistoryStatus = HistoryStatus.Ready
        override fun index(): List<ChatSession> = emptyList()
        override fun messages(sessionId: String): List<ChatMessage> = emptyList()
        override fun save(session: ChatSession, changed: List<IndexedValue<ChatMessage>>) { saved += session }
        override fun delete(sessionId: String) {}
        override fun deleteOlderThan(cutoff: Long) {}
        override fun search(query: String): Set<String> = emptySet()
    }

    @Test
    fun conversationRegistryMatchesExactCapturedSystemPrompt() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val catalog = SkillCatalog(MemoryLibraryFile(), mask = { redactSecretsDetailed(it).text }, ioDispatcher = dispatcher)
        catalog.load()
        val imported = catalog.preview("---\nname: Guia Local\n---\nSempre valide contratos antes de alterar.", "local")
        val preview = (imported as SkillImportResult.Preview).preview
        assertTrue(catalog.install(preview))

        val projectId = "local:alpha"
        val rules = listOf(
            Rule(id = "rule-alpha", text = "Use Kotlin idiomático no Alpha", scope = projectScope(projectId), enabled = true),
            Rule(id = "rule-global", text = "Responda em português objetivo", scope = "", enabled = true),
            Rule(id = "rule-off", text = "Nunca incluir esta regra desativada", scope = "", enabled = false),
        )
        val runtime = SkillRuntime(
            catalog = catalog,
            mask = { redactSecretsDetailed(it).text },
            newMark = { "mark1234" },
            rules = { rules },
        )
        val adapter = CapturingAdapter()
        val store = SessionStore(
            scope = this,
            adapters = listOf(adapter),
            prepareDispatcher = dispatcher,
            skills = runtime,
        )
        val sessionId = store.createSession(
            account = adapter.accountRef,
            modelId = "m1",
            modelName = "Modelo 1",
            projectId = projectId,
            projectName = "Alpha",
        )!!
        assertTrue(store.setSkill(sessionId, preview.skill.ref))

        val previewOrigins = store.previewOrigins(sessionId)
        val outcome = store.send(sessionId, "Revisar módulo de autenticação")
        advanceUntilIdle()
        assertTrue(outcome is SendOutcome.Started)
        assertEquals(1, adapter.captured.size)

        val capturedSystem = adapter.captured.single().system!!
        val savedSession = store.sessions.value.first { it.id == sessionId }
        assertEquals(previewOrigins, savedSession.origins)

        // Confere cada origem ativa contra o prompt efetivamente despachado
        assertTrue(capturedSystem.contains("Sempre valide contratos antes de alterar."))
        assertTrue(capturedSystem.contains("Use Kotlin idiomático no Alpha"))
        assertTrue(capturedSystem.contains("Responda em português objetivo"))
        assertFalse(capturedSystem.contains("Nunca incluir esta regra desativada"))

        val skillOrigin = savedSession.origins.first { it.kind == OriginKind.Skill }
        assertEquals("guia-local", skillOrigin.id)
        assertEquals(OriginSource.Importada, skillOrigin.source)
        assertEquals(preview.skill.digest, skillOrigin.revision)
        assertEquals("Alpha", skillOrigin.project)

        val projectRuleOrigin = savedSession.origins.first { it.kind == OriginKind.RegraProjeto }
        assertEquals("rule-alpha", projectRuleOrigin.id)
        assertEquals(OriginSource.Projeto, projectRuleOrigin.source)
        assertEquals(skillDigest("Use Kotlin idiomático no Alpha"), projectRuleOrigin.revision)
        assertEquals("Alpha", projectRuleOrigin.project)

        val globalOrigin = savedSession.origins.first { it.kind == OriginKind.AlteracaoUsuario }
        assertEquals("rule-global", globalOrigin.id)
        assertEquals(OriginSource.Usuario, globalOrigin.source)
        assertEquals(skillDigest("Responda em português objetivo"), globalOrigin.revision)
        assertTrue(globalOrigin.discarded.any { it.id == "rule-off" && it.reason == OriginReason.DESATIVADA })
    }

    @Test
    fun editorPreviewAndImproveUseSameBuilderAndMatchCapturedPrompt() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        var currentProject = OriginProject(id = "local:alpha", name = "Alpha", accessible = true)
        val rules = listOf(
            Rule(id = "r-alpha", text = "Prefira testes determinísticos", scope = projectScope("local:alpha"), enabled = true),
            Rule(id = "r-beta", text = "Regra apenas do Beta", scope = projectScope("local:beta"), enabled = true),
        )
        val capturedPayloads = mutableListOf<PreparedPayload>()
        val improver = object : PromptImprover {
            override val source: ResultSource = ResultSource.Synthetic
            override suspend fun improve(payload: PreparedPayload): ImprovedText {
                capturedPayloads += payload
                return ImprovedText("Prompt melhorado", source)
            }
        }
        val builder = PayloadBuilder(
            rules = { rules },
            activeProject = { currentProject },
        )
        val editor = EditorSession(
            scope = this,
            improver = improver,
            payloadDispatcher = dispatcher,
            payloadBuilder = builder,
        )
        editor.updateText("Escrever resumo de arquitetura")
        editor.setStructure("spec")

        val preview = (editor.buildPreview() as PayloadResult.Ready).payload
        editor.improve()
        advanceUntilIdle()

        assertEquals(1, capturedPayloads.size)
        val sent = capturedPayloads.single()
        assertEquals(preview.origins, sent.origins)
        assertEquals(preview.system, sent.system)
        assertTrue(sent.system.contains("Prefira testes determinísticos"))
        assertFalse(sent.system.contains("Regra apenas do Beta"))
        assertTrue(sent.origins.any { it.kind == OriginKind.InstrucaoInterna && it.source == OriginSource.Embutida })
        assertTrue(sent.origins.any { it.id == "structure:spec" && it.kind == OriginKind.InstrucaoInterna })
        val projRule = sent.origins.first { it.kind == OriginKind.RegraProjeto }
        assertEquals("r-alpha", projRule.id)
        assertEquals("Alpha", projRule.project)
        assertTrue(projRule.discarded.any { it.id == "r-beta" && it.reason == OriginReason.OUTRO_PROJETO })

        // Mudou projeto depois da prévia: recalcula antes de enviar e bloqueia com zero novas chamadas
        currentProject = OriginProject(id = "local:beta", name = "Beta", accessible = true)
        editor.dismissResult()
        editor.improve()
        advanceUntilIdle()

        assertEquals(1, capturedPayloads.size)
        assertEquals(ImproveState.Failed(FailureReason.OriginsChanged), editor.state.value.operation)

        // Avisada uma vez, a pessoa pode seguir com as regras do projeto atual
        editor.improve()
        advanceUntilIdle()
        assertEquals(2, capturedPayloads.size)
        assertTrue(capturedPayloads.last().system.contains("Regra apenas do Beta"))

        // Trocar o modo do próprio rascunho depois da prévia não é mudança de origem externa
        editor.dismissResult()
        editor.buildPreview()
        editor.setStructure("brief")
        editor.improve()
        advanceUntilIdle()
        assertEquals(3, capturedPayloads.size)
    }

    @Test
    fun projectFolderWithoutAccessIsUnavailableAndStaysOutOfThePrompt() {
        val builder = PayloadBuilder(activeProject = { OriginProject("local:alpha", "Alpha", accessible = false) })
        val editor = EditorSession(
            scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Dispatchers.Unconfined),
            improver = object : PromptImprover {
                override val source: ResultSource = ResultSource.Synthetic
                override suspend fun improve(payload: PreparedPayload) = ImprovedText("x", source)
            },
            payloadBuilder = builder,
        )
        editor.updateText("pedido")
        val payload = (editor.buildPreview() as PayloadResult.Ready).payload
        val folder = payload.origins.single { it.id == "project-folder" }
        assertEquals(OriginSource.Indisponivel, folder.source)
        assertFalse(folder.active)
        assertFalse(payload.system.contains("project-folder"))
    }

    @Test
    fun twoProjectsWithSameSkillAndDifferentRulesShowDistinctOriginsAndKeepReservedNameRefusal() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val catalog = SkillCatalog(MemoryLibraryFile(), mask = { redactSecretsDetailed(it).text }, ioDispatcher = dispatcher)
        catalog.load()

        // CPS15: importar nome reservado mantém a recusa
        assertEquals(
            SkillImportResult.ReservedName,
            catalog.preview("---\nname: questionario\n---\nTentativa de sobrescrever embutida", "externo"),
        )
        assertEquals(
            SkillImportResult.ReservedName,
            catalog.preview("---\nname: planejar\n---\nTentativa de sobrescrever planejar", "externo"),
        )

        val sharedSkill = BuiltInSkills.all.first { it.id == BuiltInSkills.QUESTIONNAIRE }
        val rules = listOf(
            Rule(id = "r-alpha", text = "No Alpha, retenção máxima de 7 dias", scope = projectScope("proj-alpha"), enabled = true),
            Rule(id = "r-beta", text = "No Beta, exportar em CSV simples", scope = projectScope("proj-beta"), enabled = true),
        )

        val resolvedAlpha = InstructionResolver.resolveConversation(
            skillRef = sharedSkill.ref,
            skillPinned = false,
            interview = null,
            catalog = catalog,
            rules = rules,
            projectId = "proj-alpha",
            projectName = "Alpha",
            newMark = { "m1" },
        )
        val resolvedBeta = InstructionResolver.resolveConversation(
            skillRef = sharedSkill.ref,
            skillPinned = false,
            interview = null,
            catalog = catalog,
            rules = rules,
            projectId = "proj-beta",
            projectName = "Beta",
            newMark = { "m1" },
        )

        assertNotEquals(resolvedAlpha.origins, resolvedBeta.origins)
        assertNotEquals(resolvedAlpha.system, resolvedBeta.system)

        val alphaRule = resolvedAlpha.origins.first { it.kind == OriginKind.RegraProjeto }
        val betaRule = resolvedBeta.origins.first { it.kind == OriginKind.RegraProjeto }
        assertEquals("r-alpha", alphaRule.id)
        assertEquals("Alpha", alphaRule.project)
        assertEquals("r-beta", betaRule.id)
        assertEquals("Beta", betaRule.project)
        assertNotEquals(alphaRule.revision, betaRule.revision)
        assertTrue(alphaRule.discarded.any { it.id == "r-beta" && it.reason == OriginReason.OUTRO_PROJETO })
        assertTrue(betaRule.discarded.any { it.id == "r-alpha" && it.reason == OriginReason.OUTRO_PROJETO })

        // Precedência atual de applicableRules não muda
        assertEquals(
            applicableRules(rules, workspace = "", project = "proj-alpha"),
            InstructionResolver.resolveRules(rules, projectId = "proj-alpha", projectName = "Alpha").activeTexts,
        )
    }

    @Test
    fun removedFileAppearsAsUnavailableOutsideActiveListAndOutsidePrompt() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val catalog = SkillCatalog(MemoryLibraryFile(), mask = { redactSecretsDetailed(it).text }, ioDispatcher = dispatcher)
        catalog.load()
        val imported = (catalog.preview("---\nname: Skill Temporaria\n---\nTexto secreto da skill removida", "local") as SkillImportResult.Preview).preview
        assertTrue(catalog.install(imported))
        assertTrue(catalog.remove(imported.skill.id))

        val resolved = InstructionResolver.resolveConversation(
            skillRef = imported.skill.ref,
            skillPinned = false,
            interview = null,
            catalog = catalog,
            rules = emptyList(),
            projectId = "proj-x",
            projectName = "Projeto X",
            unavailableFiles = listOf("regras.md"),
        )

        assertTrue(resolved.activeOrigins.isEmpty())
        assertEquals(2, resolved.unavailableOrigins.size)
        assertTrue(resolved.unavailableOrigins.all { it.source == OriginSource.Indisponivel && !it.active })
        assertTrue(resolved.unavailableOrigins.any { it.id == imported.skill.id && it.kind == OriginKind.Skill })
        assertTrue(resolved.unavailableOrigins.any { it.id == "regras.md" && it.kind == OriginKind.RegraProjeto && it.reason == OriginReason.ARQUIVO_REMOVIDO })
        assertEquals(null, resolved.system)
    }

    @Test
    fun neverExposesAbsolutePathCredentialOrBodyInJsonOrLogs() {
        val secretToken = "sk-proj-1234567890abcdef1234567890abcdef"
        val secretBody = "CORPO_SENSIVEL_NAO_DEVE_VAZAR_12345"
        val winPath = """C:\Users\rafael\segredos\meu-projeto"""
        val unixPath = "/home/rafael/privado/regras.md"
        val mask: (String) -> String = { redactSecretsDetailed(it).text }

        val rules = listOf(
            Rule(
                id = "$unixPath-$secretToken",
                text = "$secretBody $secretToken",
                scope = projectScope(winPath),
                enabled = true,
            ),
        )
        val resolved = InstructionResolver.resolveRules(
            rules = rules,
            projectId = winPath,
            projectName = winPath,
            mask = mask,
        )
        val origin = resolved.origins.single()
        val encoded = InstructionOriginCodec.encode(resolved.origins).toString()
        val logged = origin.toString()

        listOf(encoded, logged, origin.id, origin.project.orEmpty()).forEach { text ->
            assertFalse("Vazou caminho Windows em: $text", text.contains("""C:\Users""", ignoreCase = true))
            assertFalse("Vazou caminho Unix em: $text", text.contains("/home/rafael"))
            assertFalse("Vazou credencial em: $text", text.contains(secretToken))
            assertFalse("Vazou corpo em: $text", text.contains(secretBody))
        }
        assertEquals("meu-projeto", origin.project)
    }

    @Test
    fun changingProjectOrRuleAfterPreviewRequiresReviewWithZeroCalls() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val catalog = SkillCatalog(MemoryLibraryFile(), mask = { redactSecretsDetailed(it).text }, ioDispatcher = dispatcher)
        catalog.load()

        var rules = listOf(
            Rule(id = "r1", text = "Regra inicial do projeto A", scope = projectScope("proj-a"), enabled = true),
            Rule(id = "r2", text = "Regra exclusiva do projeto B", scope = projectScope("proj-b"), enabled = true),
        )
        val runtime = SkillRuntime(catalog, mask = { redactSecretsDetailed(it).text }, rules = { rules })
        val adapter = CapturingAdapter()
        val store = SessionStore(
            scope = this,
            adapters = listOf(adapter),
            prepareDispatcher = dispatcher,
            skills = runtime,
        )
        val sessionId = store.createSession(
            account = adapter.accountRef,
            modelId = "m1",
            modelName = "Modelo 1",
            projectId = "proj-a",
            projectName = "Projeto A",
        )!!
        store.addDraftAttachment(sessionId, null, Attachment("att-1", "notas.txt", AttachmentKind.File, "conteudo"))

        // 1. Prévia aberta; regra do projeto muda antes da confirmação -> OriginsChanged, zero chamadas
        val prepared = (store.prepareSend(sessionId, "Analisar notas") as PrepareOutcome.Ready).prepared
        rules = rules.map { if (it.id == "r1") it.copy(text = "Regra alterada depois da prévia") else it }
        assertEquals(SendOutcome.OriginsChanged, store.confirmPreparedSend(prepared))
        advanceUntilIdle()
        assertEquals(0, adapter.captured.size)

        // 2. Nova prévia e confirmação bem-sucedida
        val refreshed = (store.prepareSend(sessionId, "Analisar notas") as PrepareOutcome.Ready).prepared
        assertTrue(store.confirmPreparedSend(refreshed) is SendOutcome.Started)
        advanceUntilIdle()
        assertEquals(1, adapter.captured.size)
    }

    @Test
    fun privateModeNeverPersistsOriginsAndLegacySessionWithoutOriginsOpens() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val catalog = SkillCatalog(MemoryLibraryFile(), mask = { redactSecretsDetailed(it).text }, ioDispatcher = dispatcher)
        catalog.load()
        val rules = listOf(Rule(id = "r-priv", text = "Regra global", scope = "", enabled = true))
        val runtime = SkillRuntime(catalog, mask = { redactSecretsDetailed(it).text }, rules = { rules })
        val adapter = CapturingAdapter()
        val historyRepo = RecordingHistoryRepository()
        val history = SessionHistory(
            repository = historyRepo,
            scope = this,
            mask = { redactSecretsDetailed(it).text },
            dispatcher = dispatcher,
        )
        val store = SessionStore(
            scope = this,
            adapters = listOf(adapter),
            prepareDispatcher = dispatcher,
            history = history,
            skills = runtime,
        )

        val privateId = store.createSession(
            account = adapter.accountRef,
            modelId = "m1",
            modelName = "Modelo 1",
            isPrivate = true,
        )!!
        assertTrue(store.send(privateId, "Mensagem privada") is SendOutcome.Started)
        advanceUntilIdle()
        assertTrue(historyRepo.saved.isEmpty())

        // Sessão antiga sem campo origins continua abrindo normalmente
        val legacyJson = """
            {
              "schema": 1,
              "id": "legacy-1",
              "title": "Antiga",
              "createdAt": 1000,
              "updatedAt": 2000,
              "projectId": null,
              "projectName": null,
              "account": {"provider": "fake", "account": "acc-1", "organization": null},
              "accountName": "Fake",
              "modelId": "m1",
              "modelName": "Modelo 1",
              "favorite": false
            }
        """.trimIndent()
        val decoded = SessionCodec.decodeMeta(legacyJson)
        assertTrue(decoded is Decoded.Ok)
        assertTrue((decoded as Decoded.Ok).value.origins.isEmpty())
    }

    @Test
    fun sharedFixtureOrigensJsonDecodesAndRoundTrips() {
        val fixture = listOf(
            File("../docs/qa/spec-kit/fixtures/origens.json"),
            File("docs/qa/spec-kit/fixtures/origens.json"),
            File("../../docs/qa/spec-kit/fixtures/origens.json"),
        ).firstOrNull { it.exists() }
        assertNotNull("Fixture origens.json não encontrada", fixture)

        val root = Json.parseToJsonElement(fixture!!.readText(Charsets.UTF_8)) as JsonObject
        val cases = root["cases"] as JsonArray
        assertEquals(3, cases.size)

        for (item in cases) {
            val obj = item as JsonObject
            val contract = (obj["contract"] as kotlinx.serialization.json.JsonPrimitive).content
            when (contract) {
                "session_meta" -> {
                    val value = obj["value"] as JsonObject
                    val decoded = SessionCodec.decodeMeta(value.toString())
                    assertTrue("Falha ao decodificar ${obj["name"]}", decoded is Decoded.Ok)
                    val session = (decoded as Decoded.Ok).value
                    val roundTripped = SessionCodec.decodeMeta(SessionCodec.encodeMeta(session))
                    assertEquals(decoded, roundTripped)
                }
                "origins" -> {
                    val value = obj["value"] as JsonArray
                    val origins = InstructionOriginCodec.decode(value)
                    assertEquals(2, origins.size)
                    assertTrue(origins[0].active)
                    assertFalse(origins[1].active)
                    assertEquals(OriginSource.Indisponivel, origins[1].source)
                    assertEquals(origins, InstructionOriginCodec.decode(InstructionOriginCodec.encode(origins)))
                }
            }
        }
    }
}
