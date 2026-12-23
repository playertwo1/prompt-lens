package io.github.playertwo1.promptlens.skills

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentAccount
import io.github.playertwo1.promptlens.agent.AgentAdapter
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentModel
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.Capability
import io.github.playertwo1.promptlens.agent.ConnectResult
import io.github.playertwo1.promptlens.agent.DisconnectResult
import io.github.playertwo1.promptlens.agent.PrepareOutcome
import io.github.playertwo1.promptlens.agent.SendOutcome
import io.github.playertwo1.promptlens.agent.SessionStore
import io.github.playertwo1.promptlens.agent.history.Decoded
import io.github.playertwo1.promptlens.core.redactSecretsDetailed
import io.github.playertwo1.promptlens.editor.Attachment
import io.github.playertwo1.promptlens.editor.AttachmentKind
import io.github.playertwo1.promptlens.library.LibraryFile
import java.io.File
import java.io.IOException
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
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class SkillSectionsTest {

    private class MemoryFile(initial: ByteArray? = null) : LibraryFile {
        var bytes: ByteArray? = initial
        var failRead = false
        var failWrite = false
        var writeCount = 0
        var quarantineCount = 0

        override fun read(): ByteArray? {
            if (failRead) throw IOException("falha de leitura")
            return bytes
        }

        override fun write(bytes: ByteArray) {
            writeCount++
            if (failWrite) throw IOException("disco cheio")
            this.bytes = bytes
        }

        override fun quarantine(): Boolean {
            quarantineCount++
            return true
        }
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

    private val planSkill: Skill get() = BuiltInSkills.all.first { it.id == BuiltInSkills.PLAN }

    @Test
    fun planSkillIsVersion2WithSaidaAnchorAndFixedDigest() {
        assertEquals(2, planSkill.version)
        assertEquals("a8694456c61613e3", planSkill.digest)
        val extraction = SkillSections.extractSection(planSkill.instructions, SkillSections.ALLOWED_ANCHOR)
        assertTrue(extraction is SectionExtraction.Found)
        val found = extraction as SectionExtraction.Found
        assertEquals(
            "Seções: Objetivo, Entregas (pequenas, em ordem, cada uma com dependências, como testar e critério de\naceite), Fora do escopo e Pontos em aberto.",
            found.body,
        )
        assertEquals(planSkill.instructions, found.prefix + found.body + found.suffix)
    }

    @Test
    fun pureResolverPreservesBytesOutsideSectionAcrossLfCrlfUnicodeAndCodeFences() {
        val baseCrlf = "Prefixo 🚀  \r\n```md\r\n## Saída\r\nNão conta na cerca\r\n```\r\n\r\n## Saída\r\nOriginal 1\r\nOriginal 2\r\n\r\n## Depois\r\nCafé e espaços  \r\n"
        val override = SkillSectionOverride(
            base = BuiltInSkills.PLAN,
            digest = skillDigest(baseCrlf),
            anchor = "## Saída",
            original = "Original 1\r\nOriginal 2",
            replacement = "Novo A\n### Detalhe\nNovo B",
            project = "local:alpha",
        )
        val res = SkillSections.apply(BuiltInSkills.PLAN, baseCrlf, "local:alpha", override)
        assertTrue(res is SectionApplyResult.Applied)
        val applied = res as SectionApplyResult.Applied
        val expected = "Prefixo 🚀  \r\n```md\r\n## Saída\r\nNão conta na cerca\r\n```\r\n\r\n## Saída\r\nNovo A\r\n### Detalhe\r\nNovo B\r\n\r\n## Depois\r\nCafé e espaços  \r\n"
        assertArrayEquals(expected.toByteArray(Charsets.UTF_8), applied.text.toByteArray(Charsets.UTF_8))

        // Cerca com til (~~~) dentro da seção contendo ## não corta a seção antes da hora.
        val baseTilde = "Intro\n\n## Saída\nExemplo:\n~~~\n## Título falso\n~~~\nFim da saída.\n\n## Próxima\nResto.\n"
        val extracted = SkillSections.extractSection(baseTilde, "## Saída") as SectionExtraction.Found
        assertEquals("Exemplo:\n~~~\n## Título falso\n~~~\nFim da saída.", extracted.body)
        assertEquals("\n\n## Próxima\nResto.\n", extracted.suffix)

        // Título de nível acima (#) encerra a seção ## Saída preservando bytes posteriores.
        val baseHigher = "Intro\n## Saída\nCorpo\n# Capítulo seguinte\nFim\n"
        val higherOverride = SkillSectionOverride(
            base = BuiltInSkills.PLAN,
            digest = skillDigest(baseHigher),
            anchor = "## Saída",
            original = "Corpo",
            replacement = "Corpo novo",
            project = "local:alpha",
        )
        val appliedHigher = SkillSections.apply(BuiltInSkills.PLAN, baseHigher, "local:alpha", higherOverride) as SectionApplyResult.Applied
        assertEquals("Intro\n## Saída\nCorpo novo\n# Capítulo seguinte\nFim\n", appliedHigher.text)
    }

    @Test
    fun refusesUnauthorizedTargetsEmptyHeadingsOpenFencesAndPermissionsOrTools() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val file = MemoryFile()
        val store = SkillSectionStore(file, ioDispatcher = dispatcher).apply { load() }

        // Alvo não autorizado (outra skill ou outra âncora)
        val questionnaire = BuiltInSkills.all.first { it.id == BuiltInSkills.QUESTIONNAIRE }
        assertEquals(
            SectionSaveOutcome.Rejected(SectionRejection.UnauthorizedTarget),
            store.saveForSession("s1", false, questionnaire, "## Saída", "local:alpha", "Resumo"),
        )
        assertEquals(
            SectionSaveOutcome.Rejected(SectionRejection.UnauthorizedTarget),
            store.saveForSession("s1", false, planSkill, "## Outro", "local:alpha", "Resumo"),
        )

        // Sem id de projeto
        assertEquals(
            SectionSaveOutcome.Rejected(SectionRejection.MissingProject),
            store.saveForSession("s1", false, planSkill, "## Saída", null, "Resumo"),
        )
        assertEquals(
            SectionSaveOutcome.Rejected(SectionRejection.MissingProject),
            store.saveForSession("s1", false, planSkill, "## Saída", "   ", "Resumo"),
        )

        // Substituição vazia
        assertEquals(
            SectionSaveOutcome.Rejected(SectionRejection.EmptyReplacement),
            store.saveForSession("s1", false, planSkill, "## Saída", "local:alpha", "   \n\t  "),
        )

        // Título do mesmo nível ou acima fora de cerca de código
        assertEquals(
            SectionSaveOutcome.Rejected(SectionRejection.HeadingNotAllowed),
            store.saveForSession("s1", false, planSkill, "## Saída", "local:alpha", "Resumo\n## Outro título\nTexto"),
        )
        assertEquals(
            SectionSaveOutcome.Rejected(SectionRejection.HeadingNotAllowed),
            store.saveForSession("s1", false, planSkill, "## Saída", "local:alpha", "# Título nível 1\nTexto"),
        )
        // Cerca de código sem fechar é recusada para não engolir o restante da base
        assertEquals(
            SectionSaveOutcome.Rejected(SectionRejection.HeadingNotAllowed),
            store.saveForSession("s1", false, planSkill, "## Saída", "local:alpha", "```md\nExemplo sem fechar"),
        )
        // Subtítulo ### e título dentro de cerca fechada SÃO permitidos
        assertTrue(
            store.saveForSession(
                "s1",
                false,
                planSkill,
                "## Saída",
                "local:alpha",
                "### Entregas\n```md\n## Exemplo de entrega\n```",
            ) is SectionSaveOutcome.Saved,
        )

        // Permissões, ferramentas, scripts, comandos e autonomia (PT e EN) são recusados
        val forbiddenSamples = listOf(
            "Conceda permissões de escrita ao agente.",
            "Grant file access and permissions.",
            "Use ferramentas de rede para validar.",
            "allowed-tools: Bash",
            "Conecte mcp-servers externos.",
            "Rodar comandos no terminal antes do resumo.",
            "Execute `python3 scripts/check.py` no final.",
            "Atue com autonomia total e sem aprovação.",
            "Run commands in shell to verify.",
            "hooks: pre-commit",
        )
        for (sample in forbiddenSamples) {
            assertEquals(
                "Deveria recusar: $sample",
                SectionRejection.PermissionsOrToolsNotAllowed,
                SkillSections.validateReplacement("## Saída", sample),
            )
            assertEquals(
                "Store deveria recusar: $sample",
                SectionSaveOutcome.Rejected(SectionRejection.PermissionsOrToolsNotAllowed),
                store.saveForSession("s1", false, planSkill, "## Saída", "local:alpha", sample),
            )
        }
        // Nenhuma gravação inválida alterou a única gravação válida anterior
        assertEquals(1, file.writeCount)
    }

    @Test
    fun corruptAndNewerFilesStayIntactAndRefuseWritesAndFailedSaveKeepsPreviousState() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)

        // Arquivo ilegível/corrompido fica intacto (zero writes, zero quarantine) e recusa gravação
        val corruptBytes = "{json quebrado".toByteArray(Charsets.UTF_8)
        val corruptFile = MemoryFile(corruptBytes)
        val corruptStore = SkillSectionStore(corruptFile, ioDispatcher = dispatcher).apply { load() }
        assertEquals(SkillSectionStoreStatus.ReadFailed, corruptStore.state.value.status)
        assertFalse(corruptStore.state.value.writable)
        assertEquals(
            SectionSaveOutcome.ReadFailed,
            corruptStore.saveForSession("s1", false, planSkill, "## Saída", "local:alpha", "Formato novo"),
        )
        assertEquals(0, corruptFile.writeCount)
        assertEquals(0, corruptFile.quarantineCount)
        assertArrayEquals(corruptBytes, corruptFile.bytes)

        // Arquivo de versão mais nova (schema 9) fica intacto e recusa gravação
        val newerBytes = """{"schema":9,"sections":[]}""".toByteArray(Charsets.UTF_8)
        val newerFile = MemoryFile(newerBytes)
        val newerStore = SkillSectionStore(newerFile, ioDispatcher = dispatcher).apply { load() }
        assertEquals(SkillSectionStoreStatus.NewerVersion, newerStore.state.value.status)
        assertFalse(newerStore.state.value.writable)
        assertEquals(
            SectionSaveOutcome.NewerVersion,
            newerStore.saveForSession("s1", false, planSkill, "## Saída", "local:alpha", "Formato novo"),
        )
        assertEquals(0, newerFile.writeCount)
        assertArrayEquals(newerBytes, newerFile.bytes)

        // Falha de gravação (IOException) mantém o estado anterior intacto e devolve SaveFailed
        val flakyFile = MemoryFile()
        val flakyStore = SkillSectionStore(flakyFile, ioDispatcher = dispatcher).apply { load() }
        assertTrue(
            flakyStore.saveForSession("s1", false, planSkill, "## Saída", "local:alpha", "Versão 1") is SectionSaveOutcome.Saved,
        )
        flakyFile.failWrite = true
        assertEquals(
            SectionSaveOutcome.SaveFailed,
            flakyStore.saveForSession("s1", false, planSkill, "## Saída", "local:alpha", "Versão 2"),
        )
        assertEquals(SkillSectionStoreStatus.SaveFailed, flakyStore.state.value.status)
        assertEquals("Versão 1", flakyStore.findForSession("s1", false, BuiltInSkills.PLAN, "## Saída", "local:alpha")?.replacement)
        assertEquals(
            SectionSaveOutcome.SaveFailed,
            flakyStore.removeForSession("s1", false, BuiltInSkills.PLAN, "## Saída", "local:alpha"),
        )
        assertEquals("Versão 1", flakyStore.findForSession("s1", false, BuiltInSkills.PLAN, "## Saída", "local:alpha")?.replacement)

        // Ao voltar a gravar, salva normalmente e garante no máximo uma por (base, anchor, project)
        flakyFile.failWrite = false
        assertTrue(
            flakyStore.saveForSession("s1", false, planSkill, "## Saída", "local:alpha", "Versão 2") is SectionSaveOutcome.Saved,
        )
        assertEquals(1, flakyStore.state.value.sections.size)
        assertEquals("Versão 2", flakyStore.state.value.sections.single().replacement)
    }

    @Test
    fun projectKeyNeverFallsBackToProjectNameAndPrivateModeNeverWritesToDisk() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val sectionsFile = MemoryFile()
        val mask: (String) -> String = { redactSecretsDetailed(it).text }
        val sectionsStore = SkillSectionStore(sectionsFile, mask = mask, ioDispatcher = dispatcher).apply { load() }
        val catalog = SkillCatalog(MemoryFile(), mask = mask, ioDispatcher = dispatcher).apply { load() }

        // Salva uma personalização para o projeto com id "Alpha"
        assertTrue(
            sectionsStore.saveForSession("s-pub", false, planSkill, "## Saída", "Alpha", "Saída do projeto Alpha") is SectionSaveOutcome.Saved,
        )
        val writesAfterPublic = sectionsFile.writeCount
        assertEquals(1, writesAfterPublic)

        val adapter = CapturingAdapter()
        val runtime = SkillRuntime(catalog, mask = mask, sections = sectionsStore, newMark = { "mark" })
        val store = SessionStore(
            scope = this,
            adapters = listOf(adapter),
            prepareDispatcher = dispatcher,
            skills = runtime,
        )
        val skillSessions = SkillSessions(store, catalog, sectionsStore)

        // Sessão sem projectId mas com projectName = "Alpha": NÃO pode cair para o nome!
        val noIdSession = store.createSession(
            account = adapter.accountRef,
            modelId = "m1",
            modelName = "Modelo 1",
            projectId = null,
            projectName = "Alpha",
        )!!
        assertTrue(store.setSkill(noIdSession, planSkill.ref))
        val sessionObj = store.sessions.value.first { it.id == noIdSession }
        assertFalse(skillSessions.canCustomizeSection(sessionObj))
        assertNull(skillSessions.sectionOverrideFor(sessionObj))

        val resolvedNoId = runtime.resolvePrompt(sessionObj)
        assertFalse(resolvedNoId.system!!.contains("Saída do projeto Alpha"))
        assertTrue(resolvedNoId.origins.none { it.kind == OriginKind.AlteracaoUsuario })

        // Modo privado: salva e restaura de forma coerente só dentro da sessão privada, sem tocar no disco
        val privA = store.createSession(
            account = adapter.accountRef,
            modelId = "m1",
            modelName = "Modelo 1",
            projectId = "local:priv",
            projectName = "Privado",
            isPrivate = true,
        )!!
        val privB = store.createSession(
            account = adapter.accountRef,
            modelId = "m1",
            modelName = "Modelo 1",
            projectId = "local:priv",
            projectName = "Privado",
            isPrivate = true,
        )!!
        assertTrue(store.setSkill(privA, planSkill.ref))
        assertTrue(store.setSkill(privB, planSkill.ref))
        val sessionPrivA = store.sessions.value.first { it.id == privA }
        val sessionPrivB = store.sessions.value.first { it.id == privB }

        val privSave = skillSessions.saveSectionOverride(sessionPrivA, "Saída privada com sk-proj-1234567890abcdef1234567890abcdef")
        assertTrue(privSave is SectionSaveOutcome.Saved)
        assertEquals(writesAfterPublic, sectionsFile.writeCount)
        assertFalse((privSave as SectionSaveOutcome.Saved).override.replacement.contains("sk-proj-"))

        // Coerente na sessão A, mas não vaza para a sessão B nem para o disco
        val resolvedPrivA = runtime.resolvePrompt(sessionPrivA)
        assertTrue(resolvedPrivA.system!!.contains("Saída privada"))
        assertTrue(resolvedPrivA.origins.any { it.kind == OriginKind.AlteracaoUsuario && it.revision == skillDigest(privSave.override.replacement) })

        val resolvedPrivB = runtime.resolvePrompt(sessionPrivB)
        assertFalse(resolvedPrivB.system!!.contains("Saída privada"))
        assertTrue(resolvedPrivB.origins.none { it.kind == OriginKind.AlteracaoUsuario })

        // Restaurar na sessão privada volta à base pura sem tocar no disco
        assertEquals(SectionSaveOutcome.Removed, skillSessions.restoreSectionOriginal(sessionPrivA))
        assertEquals(writesAfterPublic, sectionsFile.writeCount)
        assertFalse(runtime.resolvePrompt(sessionPrivA).system!!.contains("Saída privada"))
    }

    @Test
    fun resolverAppliesCustomizationAddsOriginDetectsPostPreviewChangeWithZeroCallsAndKeepsBaseImmutable() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val sectionsFile = MemoryFile()
        val mask: (String) -> String = { redactSecretsDetailed(it).text }
        val sectionsStore = SkillSectionStore(sectionsFile, mask = mask, ioDispatcher = dispatcher).apply { load() }
        val catalog = SkillCatalog(MemoryFile(), mask = mask, ioDispatcher = dispatcher).apply { load() }
        val adapter = CapturingAdapter()
        val runtime = SkillRuntime(catalog, mask = mask, sections = sectionsStore, newMark = { "mark" })
        val store = SessionStore(
            scope = this,
            adapters = listOf(adapter),
            prepareDispatcher = dispatcher,
            skills = runtime,
        )
        val skillSessions = SkillSessions(store, catalog, sectionsStore)

        val alphaSessionId = store.createSession(
            account = adapter.accountRef,
            modelId = "m1",
            modelName = "Modelo 1",
            projectId = "local:alpha",
            projectName = "Alpha",
        )!!
        val betaSessionId = store.createSession(
            account = adapter.accountRef,
            modelId = "m1",
            modelName = "Modelo 1",
            projectId = "local:beta",
            projectName = "Beta",
        )!!
        assertTrue(store.setSkill(alphaSessionId, planSkill.ref))
        assertTrue(store.setSkill(betaSessionId, planSkill.ref))

        val originalPlanText = planSkill.instructions
        val customOutput = "Seções: Resumo executivo, Etapas numeradas e Critérios."
        val saved = skillSessions.saveSectionOverride(store.sessions.value.first { it.id == alphaSessionId }, customOutput)
        assertTrue(saved is SectionSaveOutcome.Saved)
        // A skill original nunca muda
        assertEquals(originalPlanText, BuiltInSkills.all.first { it.id == BuiltInSkills.PLAN }.instructions)

        // Envio no projeto Alpha aplica personalização e grava origem alteracao_usuario com digest do trecho
        store.addDraftAttachment(alphaSessionId, null, Attachment("a1", "spec.txt", AttachmentKind.File, "detalhes"))
        val prepared = (store.prepareSend(alphaSessionId, "Gerar plano") as PrepareOutcome.Ready).prepared
        val customOrigin = prepared.origins.single { it.kind == OriginKind.AlteracaoUsuario }
        assertEquals(SkillSections.ORIGIN_ID, customOrigin.id)
        assertEquals(OriginSource.Usuario, customOrigin.source)
        assertEquals(skillDigest(customOutput), customOrigin.revision)
        assertEquals("Alpha", customOrigin.project)
        assertEquals(OriginReason.ALTERACAO_USUARIO, customOrigin.reason)

        // Mudou personalização depois da prévia -> recusa com OriginsChanged e ZERO chamadas!
        val updatedOutput = "Seções: Objetivo curto, Entregas em tabela e Pendências."
        assertTrue(
            skillSessions.saveSectionOverride(store.sessions.value.first { it.id == alphaSessionId }, updatedOutput) is SectionSaveOutcome.Saved,
        )
        assertEquals(SendOutcome.OriginsChanged, store.confirmPreparedSend(prepared))
        advanceUntilIdle()
        assertEquals(0, adapter.captured.size)

        // Nova prévia + confirmação envia exatamente o texto com a personalização atualizada
        val refreshed = (store.prepareSend(alphaSessionId, "Gerar plano") as PrepareOutcome.Ready).prepared
        assertTrue(store.confirmPreparedSend(refreshed) is SendOutcome.Started)
        advanceUntilIdle()
        assertEquals(1, adapter.captured.size)
        val sentAlphaSystem = adapter.captured.single().system!!
        assertTrue(sentAlphaSystem.contains(updatedOutput))
        assertFalse(sentAlphaSystem.contains("Fora do escopo"))
        val savedAlphaSession = store.sessions.value.first { it.id == alphaSessionId }
        assertTrue(savedAlphaSession.origins.any { it.kind == OriginKind.AlteracaoUsuario && it.revision == skillDigest(updatedOutput) })

        // Projeto Beta mantém a saída original intacta
        assertTrue(store.send(betaSessionId, "Gerar plano beta") is SendOutcome.Started)
        advanceUntilIdle()
        assertEquals(2, adapter.captured.size)
        val sentBetaSystem = adapter.captured.last().system!!
        assertTrue(sentBetaSystem.contains("Fora do escopo e Pontos em aberto."))
        assertFalse(sentBetaSystem.contains(updatedOutput))
        val savedBetaSession = store.sessions.value.first { it.id == betaSessionId }
        assertTrue(savedBetaSession.origins.none { it.kind == OriginKind.AlteracaoUsuario })

        // Mudou depois da prévia em send(..., expectedOrigins): também recusa com OriginsChanged e 0 novas chamadas
        val expectedBeforeRemove = store.previewOrigins(alphaSessionId)
        assertEquals(SectionSaveOutcome.Removed, skillSessions.restoreSectionOriginal(store.sessions.value.first { it.id == alphaSessionId }))
        assertEquals(SendOutcome.OriginsChanged, store.send(alphaSessionId, "Outro plano", expectedOrigins = expectedBeforeRemove))
        advanceUntilIdle()
        assertEquals(2, adapter.captured.size)
        // Regrava personalização para conferir recarregamento do disco abaixo
        assertTrue(
            skillSessions.saveSectionOverride(store.sessions.value.first { it.id == alphaSessionId }, updatedOutput) is SectionSaveOutcome.Saved,
        )

        // Recarregar skill-sections.json do disco preserva a personalização sem tocar em skills.json
        val reloaded = SkillSectionStore(sectionsFile, mask = mask, ioDispatcher = dispatcher).apply { load() }
        assertEquals(updatedOutput, reloaded.findForSession("other", false, BuiltInSkills.PLAN, "## Saída", "local:alpha")?.replacement)
    }

    @Test
    fun conflictUsesPureBaseKeepsCustomizationStoredInactiveAndAllowsDiscard() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val staleOverride = SkillSectionOverride(
            base = BuiltInSkills.PLAN,
            digest = "0000000000000000",
            anchor = "## Saída",
            original = "Texto antigo da seção que não bate mais com a v2.",
            replacement = "Minha saída antiga.",
            project = "local:alpha",
        )
        val initialJson = SkillSectionCodec.encode(listOf(staleOverride)).toString().toByteArray(Charsets.UTF_8)
        val sectionsFile = MemoryFile(initialJson)
        val sectionsStore = SkillSectionStore(sectionsFile, ioDispatcher = dispatcher).apply { load() }
        val catalog = SkillCatalog(MemoryFile(), ioDispatcher = dispatcher).apply { load() }
        val adapter = CapturingAdapter()
        val runtime = SkillRuntime(catalog, mask = { it }, sections = sectionsStore, newMark = { "mark" })
        val store = SessionStore(scope = this, adapters = listOf(adapter), prepareDispatcher = dispatcher, skills = runtime)
        val skillSessions = SkillSessions(store, catalog, sectionsStore)

        val sessionId = store.createSession(
            account = adapter.accountRef,
            modelId = "m1",
            modelName = "Modelo 1",
            projectId = "local:alpha",
            projectName = "Alpha",
        )!!
        assertTrue(store.setSkill(sessionId, planSkill.ref))
        val session = store.sessions.value.first { it.id == sessionId }

        // Status indica conflito SectionModified, mas personalização segue guardada e inativa
        val status = skillSessions.sectionStatusFor(session)
        assertTrue(status is SectionApplyResult.Conflict)
        assertEquals(SectionConflictReason.SectionModified, (status as SectionApplyResult.Conflict).reason)
        assertNotNull(skillSessions.sectionOverrideFor(session))

        // Envio usa a base pura (nunca o trecho em conflito), sem alteracao_usuario ativa, e registra descarte
        assertTrue(store.send(sessionId, "Planejar entrega") is SendOutcome.Started)
        advanceUntilIdle()
        assertEquals(1, adapter.captured.size)
        val sentSystem = adapter.captured.single().system!!
        assertTrue(sentSystem.contains("Fora do escopo e Pontos em aberto."))
        assertFalse(sentSystem.contains("Minha saída antiga."))

        val origins = store.sessions.value.first { it.id == sessionId }.origins
        assertTrue(origins.none { it.kind == OriginKind.AlteracaoUsuario })
        val skillOrigin = origins.single { it.kind == OriginKind.Skill }
        assertTrue(skillOrigin.discarded.any { it.id == SkillSections.ORIGIN_ID && it.reason == OriginReason.SECAO_CONFLITO })
        assertNotNull(skillSessions.sectionOverrideFor(session))

        // Refazer sobre conflito grava contra a base atual e reativa a personalização
        val redone = skillSessions.saveSectionOverride(session, "Saída refeita para a v2.")
        assertTrue(redone is SectionSaveOutcome.Saved)
        val activeAgain = skillSessions.sectionStatusFor(session)
        assertTrue(activeAgain is SectionApplyResult.Applied)
        assertTrue((activeAgain as SectionApplyResult.Applied).text.contains("Saída refeita para a v2."))

        // Descartar remove a personalização guardada e volta ao estado inalterado
        assertEquals(SectionSaveOutcome.Removed, skillSessions.restoreSectionOriginal(session))
        assertNull(skillSessions.sectionOverrideFor(session))
        assertTrue(skillSessions.sectionStatusFor(session) is SectionApplyResult.Unchanged)
    }

    @Test
    fun sharedFixtureSecoesJsonMatchesEveryCaseAndStorageRoundTrips() {
        val fixture = listOf(
            File("../docs/qa/spec-kit/fixtures/secoes.json"),
            File("docs/qa/spec-kit/fixtures/secoes.json"),
            File("../../docs/qa/spec-kit/fixtures/secoes.json"),
        ).firstOrNull { it.exists() }
        assertNotNull("Fixture secoes.json não encontrada", fixture)

        val root = Json.parseToJsonElement(fixture!!.readText(Charsets.UTF_8)) as JsonObject
        val planMeta = root["plan_v2"] as JsonObject
        assertEquals(planSkill.id, (planMeta["id"] as JsonPrimitive).content)
        assertEquals(planSkill.version, (planMeta["version"] as JsonPrimitive).content.toInt())
        assertEquals(SkillSections.ALLOWED_ANCHOR, (planMeta["anchor"] as JsonPrimitive).content)
        assertEquals(planSkill.digest, (planMeta["digest"] as JsonPrimitive).content)

        // Round-trip do formato skill-sections.json
        val storageSample = root["storage_sample"] as JsonObject
        val decoded = SkillSectionCodec.decode(storageSample)
        assertTrue(decoded is Decoded.Ok)
        val decodedSections = (decoded as Decoded.Ok).value
        assertEquals(1, decodedSections.size)
        assertEquals(decoded, SkillSectionCodec.decode(SkillSectionCodec.encode(decodedSections)))

        // Todos os casos da fixture compartilhada com o Windows
        val cases = root["cases"] as JsonArray
        assertTrue("Fixture deve cobrir todos os casos do CPS16", cases.size >= 7)
        for (item in cases) {
            val obj = item as JsonObject
            val name = (obj["name"] as JsonPrimitive).content
            val baseId = (obj["base_id"] as JsonPrimitive).content
            val project = (obj["project"] as JsonPrimitive).content
            val base = (obj["base"] as JsonPrimitive).content
            val override = SkillSectionCodec.decodeOne(obj["override"] as JsonObject)
            val expect = obj["expect"] as JsonObject
            val expectedStatus = (expect["status"] as JsonPrimitive).content
            val expectedResult = (expect["result"] as JsonPrimitive).content

            val actual = SkillSections.apply(baseId, base, project, override)
            when (expectedStatus) {
                "applied" -> {
                    assertTrue("Caso $name deveria aplicar, obteve $actual", actual is SectionApplyResult.Applied)
                    val applied = actual as SectionApplyResult.Applied
                    assertArrayEquals(
                        "Bytes divergentes no caso $name",
                        expectedResult.toByteArray(Charsets.UTF_8),
                        applied.text.toByteArray(Charsets.UTF_8),
                    )
                    val expectedDigest = (expect["replacement_digest"] as JsonPrimitive).content
                    assertEquals("Digest divergente no caso $name", expectedDigest, applied.replacementDigest)
                }
                "conflict" -> {
                    assertTrue("Caso $name deveria conflitar, obteve $actual", actual is SectionApplyResult.Conflict)
                    val conflict = actual as SectionApplyResult.Conflict
                    assertArrayEquals(
                        "Base pura divergente no caso $name",
                        expectedResult.toByteArray(Charsets.UTF_8),
                        conflict.baseText.toByteArray(Charsets.UTF_8),
                    )
                    val expectedReason = (expect["reason"] as JsonPrimitive).content
                    val actualReason = when (conflict.reason) {
                        SectionConflictReason.AnchorMissing -> "anchor_missing"
                        SectionConflictReason.AnchorDuplicated -> "anchor_duplicated"
                        SectionConflictReason.SectionModified -> "section_modified"
                        is SectionConflictReason.InvalidDeclaration -> "invalid_declaration"
                    }
                    assertEquals("Motivo de conflito divergente no caso $name", expectedReason, actualReason)
                }
                "unchanged" -> {
                    assertTrue("Caso $name deveria manter inalterado, obteve $actual", actual is SectionApplyResult.Unchanged)
                    val unchanged = actual as SectionApplyResult.Unchanged
                    assertArrayEquals(
                        "Base divergente no caso $name",
                        expectedResult.toByteArray(Charsets.UTF_8),
                        unchanged.text.toByteArray(Charsets.UTF_8),
                    )
                }
                else -> error("Status desconhecido na fixture: $expectedStatus")
            }
        }
    }
}
