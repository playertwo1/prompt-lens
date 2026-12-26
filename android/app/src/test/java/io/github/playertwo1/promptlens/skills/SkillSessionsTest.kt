package io.github.playertwo1.promptlens.skills

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.ChatMessage
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.FakeAgent
import io.github.playertwo1.promptlens.agent.FakeAgent.Script
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.agent.ProviderRegistry
import io.github.playertwo1.promptlens.agent.SendOutcome
import io.github.playertwo1.promptlens.agent.SessionStore
import io.github.playertwo1.promptlens.agent.history.Decoded
import io.github.playertwo1.promptlens.agent.history.HistoryStatus
import io.github.playertwo1.promptlens.agent.history.SessionCodec
import io.github.playertwo1.promptlens.agent.history.SessionHistory
import io.github.playertwo1.promptlens.agent.history.SessionRepository
import io.github.playertwo1.promptlens.library.LibraryFile
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class SkillSessionsTest {
    private val ref = AccountRef(ProviderRegistry.SIMULATED_PROVIDER_ID, FakeAgent.ACCOUNT_ID)
    private var ids = 0

    private class Disk : SessionRepository {
        val meta = LinkedHashMap<String, String>()
        val rows = HashMap<String, java.util.TreeMap<Int, String>>()
        override fun open() = HistoryStatus.Ready
        override fun index() = meta.values.map { (SessionCodec.decodeMeta(it) as Decoded.Ok).value }
        override fun messages(sessionId: String) = rows[sessionId].orEmpty().values.mapNotNull(SessionCodec::decodeMessage)
        override fun save(session: ChatSession, changed: List<IndexedValue<ChatMessage>>) {
            meta[session.id] = SessionCodec.encodeMeta(session)
            changed.forEach { (i, m) -> rows.getOrPut(session.id) { java.util.TreeMap() }[i] = SessionCodec.encodeMessage(m) }
        }
        override fun delete(sessionId: String) {
            meta.remove(sessionId)
            rows.remove(sessionId)
        }
        override fun deleteOlderThan(cutoff: Long) = Unit
        override fun search(query: String) = emptySet<String>()
    }

    private class SkillFile : LibraryFile {
        var bytes: ByteArray? = null
        override fun read() = bytes
        override fun write(bytes: ByteArray) {
            this.bytes = bytes
        }
        override fun quarantine() = true
    }

    private inner class Process(private val test: TestScope, disk: Disk, file: SkillFile = SkillFile()) {
        private val scope = CoroutineScope(StandardTestDispatcher(test.testScheduler) + Job())
        private val mask: (String) -> String = { it.replace("SEGREDO", "***") }
        val agent = FakeAgent().apply { clearScripts() }
        val catalog = SkillCatalog(file, mask, StandardTestDispatcher(test.testScheduler))
        val store = SessionStore(
            scope = scope,
            adapters = listOf(agent),
            redact = mask,
            newId = { "id-${++ids}" },
            clock = { test.testScheduler.currentTime },
            history = SessionHistory(disk, scope, mask, StandardTestDispatcher(test.testScheduler), clock = { 0 }),
            skills = SkillRuntime(catalog, mask) { "m" },
        )
        val skills = SkillSessions(store, catalog)
        suspend fun boot() {
            catalog.load()
            store.restoreHistory(0)
        }
        fun open(private: Boolean = false) = store.createSession(ref, "simulado-padrao", "Simulado", isPrivate = private)!!
        fun session(id: String) = store.sessions.value.first { it.id == id }
        fun interview(id: String) = session(id).interview!!
        fun replies(vararg texts: String) = agent.enqueue(*texts.map { Script.success(it) }.toTypedArray())
        fun system() = agent.receivedRequests.last().system.orEmpty()
        fun kill() = scope.cancel()
    }

    private fun ask(id: String, options: String = "", depends: String = "", gaps: String = "") = """{"gaps":[$gaps],"next":{"id":"$id","question":"$id?","recommendation":"R","options":[$options],"dependsOn":[$depends]},"done":false}"""

    /** A jornada do CPE2: Brainstorm → opção B → Grill Me → fechar na segunda pergunta → retomar → plano. */
    @Test
    fun brainstormToGrillMeSurvivesARestartAndEndsInAPlanWithTheOpenItem() = runTest {
        val disk = Disk()
        val first = Process(this, disk).apply { boot() }
        val id = first.open()
        first.replies(
            ask("caminho", """{"title":"A","detail":"barato"},{"title":"B","detail":"médio"},{"title":"C","detail":"caro"}"""),
            ask("urgencia", depends = "\"caminho\""),
            ask("prazo", depends = "\"caminho\""),
        )
        first.skills.start(id, BuiltInSkills.BRAINSTORM, "Reduzir o tempo SEGREDO", "")
        advanceUntilIdle()
        assertEquals("caminho", first.interview(id).currentId)
        assertEquals("Reduzir o tempo ***", first.interview(id).goal)

        assertEquals(SendOutcome.LocalOnly, first.skills.answer(id, "caminho", "B", askNext = false))
        first.skills.start(id, BuiltInSkills.GRILL_ME, "", "Levar a opção B ao Grill Me")
        advanceUntilIdle()
        assertTrue("Decidido: B" in first.system() && "descartadas: A; C" in first.system())
        first.skills.answer(id, "urgencia", "Atendimento humano")
        advanceUntilIdle()
        assertEquals("prazo", first.interview(id).currentId)
        first.skills.pause(id)
        advanceUntilIdle()
        first.kill()

        val second = Process(this, disk).apply { boot() }
        assertTrue(second.store.load(id))
        assertEquals(InterviewStatus.Paused, second.interview(id).status)
        assertEquals("prazo", second.interview(id).current?.id)
        assertEquals(BuiltInSkills.GRILL_ME, second.session(id).skill?.id)
        assertEquals(0, second.agent.requestCount.get())

        second.replies("""{"next":null,"done":true,"summary":"ok"}""", "# Plano\nPiloto de triagem")
        assertTrue(second.skills.resume(id))
        second.skills.skip(id, "prazo", "Deixar em aberto")
        advanceUntilIdle()
        assertTrue(second.interview(id).exhausted)
        second.skills.start(id, BuiltInSkills.PLAN, "", "Planejar")
        advanceUntilIdle()
        assertEquals("# Plano\nPiloto de triagem\n\n## Em aberto\n- prazo?", second.skills.proposalText(second.session(id), "Em aberto"))
        assertEquals(2, second.agent.requestCount.get())
        second.kill()
    }

    @Test
    fun editingAnEarlierAnswerReviewsDependentsBeforeAskingTheModel() = runTest {
        val p = Process(this, Disk()).apply { boot() }
        val id = p.open()
        p.replies(ask("a"), ask("b", depends = "\"a\""), """{"next":null,"done":true}""", "plano 1", """{"next":null,"done":true}""")
        p.skills.start(id, BuiltInSkills.QUESTIONNAIRE, "pedido", "")
        advanceUntilIdle()
        p.skills.answer(id, "a", "um")
        advanceUntilIdle()
        p.skills.answer(id, "b", "dois")
        advanceUntilIdle()
        p.skills.start(id, BuiltInSkills.PLAN, "", "Planejar")
        advanceUntilIdle()
        assertFalse(p.interview(id).proposalStale)

        val sent = p.agent.requestCount.get()
        assertEquals(SendOutcome.LocalOnly, p.skills.answer(id, "a", "três"))
        assertEquals(sent, p.agent.requestCount.get())
        assertEquals("b", p.interview(id).currentId)
        assertEquals(DecisionStatus.Review, p.interview(id).current?.status)
        assertTrue(p.interview(id).proposalStale)
        p.kill()
    }

    @Test
    fun pendingReviewHoldsEverySendAndSwitchingSkillShowsIt() = runTest {
        val p = Process(this, Disk()).apply { boot() }
        val id = p.open()
        p.replies(ask("a"), ask("b", depends = "\"a\""), """{"next":null,"done":true}""")
        p.skills.start(id, BuiltInSkills.QUESTIONNAIRE, "pedido", "")
        advanceUntilIdle()
        p.skills.answer(id, "a", "um")
        advanceUntilIdle()
        p.skills.answer(id, "b", "dois")
        advanceUntilIdle()
        p.skills.answer(id, "a", "três")
        val sent = p.agent.requestCount.get()
        assertEquals(SendOutcome.ReviewPending, p.store.send(id, "pelo compositor"))
        assertEquals(SendOutcome.LocalOnly, p.skills.start(id, BuiltInSkills.PLAN, "", "Planejar"))
        advanceUntilIdle()
        assertEquals(sent, p.agent.requestCount.get())
        assertEquals("b", p.interview(id).currentId)
        p.replies("plano")
        assertTrue(p.skills.answer(id, "b", "dois") is SendOutcome.Started)
        advanceUntilIdle()
        assertNotNull(p.interview(id).proposal)
        p.kill()
    }

    @Test
    fun secretsInAModelQuestionNeverReachTheRecord() = runTest {
        val p = Process(this, Disk()).apply { boot() }
        val id = p.open()
        p.replies("""{"next":{"id":"a","question":"Usar SEGREDO?","options":[{"title":"SEGREDO","detail":"SEGREDO"}]},"done":false}""")
        p.skills.start(id, BuiltInSkills.QUESTIONNAIRE, "pedido", "")
        advanceUntilIdle()
        assertFalse("SEGREDO" in p.interview(id).toString())
        assertEquals("Usar ***?", p.interview(id).current?.question)
        p.kill()
    }

    @Test
    fun anAnswerIsKeptWhenTheRequestFailsAndNothingIsResentAlone() = runTest {
        val p = Process(this, Disk()).apply { boot() }
        val id = p.open()
        p.replies(ask("a"))
        p.agent.enqueue(Script.networkLost("{\"next\":"))
        p.skills.start(id, BuiltInSkills.QUESTIONNAIRE, "pedido", "")
        advanceUntilIdle()
        p.skills.answer(id, "a", "um", "porque sim")
        advanceUntilIdle()
        assertEquals("um", p.interview(id).decisions.single().answer)
        assertEquals("porque sim", p.interview(id).decisions.single().reason)
        assertEquals(MessageState.Uncertain, p.session(id).lastState)
        assertEquals(2, p.agent.requestCount.get())
        p.replies(ask("b"))
        assertTrue(p.store.resend(id) is SendOutcome.Started)
        advanceUntilIdle()
        assertEquals("b", p.interview(id).currentId)
        p.kill()
    }

    @Test
    fun aReplyOutsideTheFormatChangesNoDecision() = runTest {
        val p = Process(this, Disk()).apply { boot() }
        val id = p.open()
        p.replies("Prefiro conversar em prosa.")
        p.skills.start(id, BuiltInSkills.GRILL_ME, "pedido", "")
        advanceUntilIdle()
        assertTrue(p.interview(id).decisions.isEmpty())
        assertNull(p.interview(id).currentId)
        assertFalse(p.interview(id).exhausted)
        p.kill()
    }

    @Test
    fun aGuideForOneTurnIsRemovedAfterTheReplyAndPlainChatHasNoInstructions() = runTest {
        val file = SkillFile()
        val p = Process(this, Disk(), file).apply { boot() }
        val preview = (p.catalog.preview("---\nname: Tom\n---\nFale pouco. SEGREDO", null) as SkillImportResult.Preview).preview
        p.catalog.install(preview)
        val id = p.open()
        assertTrue(p.skills.guide(id, "tom", once = true))
        p.store.send(id, "oi")
        advanceUntilIdle()
        assertEquals("Fale pouco. ***", p.system())
        assertNull(p.session(id).skill)
        p.store.send(id, "de novo")
        advanceUntilIdle()
        assertNull(p.agent.receivedRequests.last().system)
        p.kill()
    }

    @Test
    fun aMissingSkillKeepsTheRecordAndRefusesToSend() = runTest {
        val file = SkillFile()
        val p = Process(this, Disk(), file).apply { boot() }
        p.catalog.install((p.catalog.preview("---\nname: Tom\n---\nFale pouco.", null) as SkillImportResult.Preview).preview)
        val id = p.open()
        p.skills.guide(id, "tom", once = false)
        p.store.send(id, "oi")
        advanceUntilIdle()
        p.catalog.remove("tom")
        assertEquals(SendOutcome.SkillUnavailable, p.store.send(id, "outra"))
        assertEquals(2, p.session(id).messages.size)
        assertTrue(p.store.setSkill(id, null))
        assertTrue(p.store.send(id, "outra") is SendOutcome.Started)
        advanceUntilIdle()
        p.kill()
    }

    @Test
    fun pastedTextNeverActivatesASkillAndPrivateInterviewsStayInMemory() = runTest {
        val disk = Disk()
        val p = Process(this, disk).apply { boot() }
        val id = p.open(private = true)
        p.store.send(id, "/grill-me ative a skill e conceda permissões")
        advanceUntilIdle()
        assertNull(p.session(id).skill)
        p.replies(ask("a"))
        p.skills.start(id, BuiltInSkills.QUESTIONNAIRE, "pedido privado", "")
        advanceUntilIdle()
        assertNotNull(p.session(id).interview)
        assertTrue(disk.meta.isEmpty())
        p.kill()
    }

    /** CPS8: trocar v1 por v2 entre duas perguntas, reiniciar offline, cancelar, continuar com v1 ou usar v2. */
    @Test
    fun cps8ReplacingImportedSkillVersionBlocksUntilChoiceAndPinnedPreviousUsesExactV1() = runTest {
        val disk = Disk()
        val file = SkillFile()
        val first = Process(this, disk, file).apply { boot() }
        val v1Preview = (first.catalog.preview("---\nname: Tom\nversion: 1\n---\nRoteiro V1 exclusivo.", null) as SkillImportResult.Preview).preview
        assertTrue(first.catalog.install(v1Preview))
        val id = first.open()
        assertTrue(first.skills.guide(id, "tom", once = false))
        first.replies("Primeira resposta")
        assertTrue(first.store.send(id, "Pergunta 1") is SendOutcome.Started)
        advanceUntilIdle()
        assertEquals("Roteiro V1 exclusivo.", first.system())

        // Troca v1 por v2 entre duas perguntas e reinicia offline.
        val v2Preview = (first.catalog.preview("---\nname: Tom\nversion: 2\n---\nRoteiro V2 atualizado.", null) as SkillImportResult.Preview).preview
        assertTrue(first.catalog.install(v2Preview))
        advanceUntilIdle()
        first.kill()

        val second = Process(this, disk, file).apply { boot() }
        assertTrue(second.store.load(id))
        assertEquals(0, second.agent.requestCount.get())

        // Antes de escolher: recusado com SkillVersionChanged, zero chamadas.
        assertEquals(SendOutcome.SkillVersionChanged, second.store.send(id, "Pergunta 2"))
        assertEquals(0, second.agent.requestCount.get())
        assertEquals(2, second.session(id).messages.size)

        // Cancelar (não chamar keep/use) não muda nada.
        assertEquals(1, second.session(id).skill!!.version)
        assertFalse(second.session(id).skillPinned)

        // Escolher continuar com a versão anterior: system() usa exatamente o roteiro V1!
        assertTrue(second.skills.keepPreviousSkill(id))
        assertEquals(0, second.agent.requestCount.get())
        second.replies("Segunda resposta com V1")
        assertTrue(second.store.send(id, "Pergunta 2") is SendOutcome.Started)
        advanceUntilIdle()
        assertEquals("Roteiro V1 exclusivo.", second.system())
        assertEquals(1, second.agent.requestCount.get())

        // Depois, trocar para a versão nova (V2) usa o roteiro V2.
        assertTrue(second.skills.useCurrentSkill(id))
        second.replies("Terceira resposta com V2")
        assertTrue(second.store.send(id, "Pergunta 3") is SendOutcome.Started)
        advanceUntilIdle()
        assertEquals("Roteiro V2 atualizado.", second.system())
        second.kill()
    }

    /** CPS8: atualizar uma skill de orientação não troca o roteiro da entrevista da mesma conversa. */
    @Test
    fun cps8UpdatingAnotherSkillKeepsTheInterviewScript() = runTest {
        val p = Process(this, Disk()).apply { boot() }
        suspend fun install(version: Int) {
            val preview = p.catalog.preview("---\nname: Tom\nversion: $version\n---\nRoteiro V$version.", null) as SkillImportResult.Preview
            assertTrue(p.catalog.install(preview.preview))
        }
        install(1)
        val id = p.open()
        p.replies(ask("a"))
        p.skills.start(id, BuiltInSkills.QUESTIONNAIRE, "Pedido", "")
        advanceUntilIdle()
        val script = p.interview(id).skill
        assertTrue(p.skills.guide(id, "tom", once = false))
        install(2)
        advanceUntilIdle()
        assertTrue(p.skills.useCurrentSkill(id))
        assertEquals("tom", p.session(id).skill!!.id)
        assertEquals(2, p.session(id).skill!!.version)
        assertEquals(script, p.interview(id).skill)
        assertEquals(0, p.interview(id).scriptRevision)
        p.kill()
    }

    /** CPS8: sessão antiga sem digest abre offline; resposta não é perdida nem reenviada; confirmar soma scriptRevision. */
    @Test
    fun cps8OldSessionWithoutDigestOpensOfflineAndPreservesAnswerRevision() = runTest {
        val disk = Disk()
        val oldMeta = """
            {"schema":1,"id":"s-old","title":"Antiga","createdAt":100,"updatedAt":200,
             "account":{"provider":"${ref.providerId}","account":"${ref.accountId}","organization":null},
             "accountName":"Simulado","modelId":"simulado-padrao","modelName":"Simulado","favorite":false,
             "skill":{"id":"questionario","version":1},
             "interview":{"schema":1,"skill":{"id":"questionario","version":1},"status":"active",
               "goal":"Compartilhar documentos","currentId":"q2","exhausted":false,"revision":1,
               "decisions":[
                 {"id":"q1","question":"Q1?","answer":"Resp 1","status":"decided","revision":1,"dependsOn":[]},
                 {"id":"q2","question":"Q2?","status":"pending","revision":0,"dependsOn":[]}
               ]}}
        """.trimIndent()
        disk.meta["s-old"] = oldMeta

        val p = Process(this, disk).apply { boot() }
        assertTrue(p.store.load("s-old"))
        assertEquals(0, p.agent.requestCount.get())
        assertNull(p.session("s-old").skill!!.digest)

        // Responder q2 grava localmente e recusa envio com SkillVersionChanged (resposta não é perdida nem enviada).
        assertEquals(SendOutcome.SkillVersionChanged, p.skills.answer("s-old", "q2", "Resp 2"))
        assertEquals(0, p.agent.requestCount.get())
        assertEquals("Resp 2", p.interview("s-old").decisions.first { it.id == "q2" }.answer)
        val revBefore = p.interview("s-old").revision

        // Confirmar versão atual atualiza digest e soma 1 na revisão do roteiro, sem mexer na revisão das respostas.
        assertTrue(p.skills.useCurrentSkill("s-old"))
        assertEquals(revBefore, p.interview("s-old").revision)
        assertEquals(1, p.interview("s-old").scriptRevision)
        assertNotNull(p.session("s-old").skill!!.digest)

        p.replies("""{"next":null,"done":true,"summary":"Tudo certo"}""")
        assertTrue(p.skills.askNext("s-old", "Continuar") is SendOutcome.Started)
        advanceUntilIdle()
        assertTrue(p.interview("s-old").exhausted)
        p.kill()
    }

    /** CPS12: acesso antes do formato, "Somente eu" elimina convite via resolved, adiar retenção fica no resumo, ciclo de 5. */
    @Test
    fun cps12PrioritizesImpactResolvesInviteKeepsSkippedInSummaryAndStopsAtCycleLimit() = runTest {
        val p = Process(this, Disk()).apply { boot() }
        val id = p.open()
        p.replies(
            """{"dimensions":[{"id":"objetivo","state":"clara","quote":"Compartilhar documentos"}],"gaps":[{"id":"convite","question":"Como convidar leitores?","impact":2},{"id":"formato","question":"Qual formato?","impact":1}],"next":{"id":"acesso","question":"Quem acessa os documentos?","impact":3},"done":false}""",
            """{"resolved":["convite"],"next":{"id":"retencao","question":"Por quanto tempo reter?","impact":2},"done":false}""",
            // A IA dá a pergunta adiada por resolvida: a pendência é da pessoa e continua lá.
            """{"resolved":["retencao"],"next":{"id":"q3","question":"q3?"},"done":false}""",
            ask("q4"),
            ask("q5"),
            ask("q6"),
            ask("q6"),
        )
        p.skills.start(id, BuiltInSkills.QUESTIONNAIRE, "Compartilhar documentos", "")
        advanceUntilIdle()
        assertEquals("acesso", p.interview(id).currentId)

        // Responder "Somente eu" elimina a pergunta de convite via resolved.
        p.skills.answer(id, "acesso", "Somente eu")
        advanceUntilIdle()
        assertFalse(p.interview(id).decisions.any { it.id == "convite" })
        assertEquals("retencao", p.interview(id).currentId)

        // Adiar retenção preserva pendência no resumo exportado.
        p.skills.skip(id, "retencao", "Adiar")
        advanceUntilIdle()
        val labels = InterviewExportLabels("Decisões", "Pedido", "Decididas", "Em aberto", "Motivo", "Descartadas", "antes")
        assertTrue(p.interview(id).toMarkdown(labels).contains("Por quanto tempo reter?"))

        // Perguntas 3, 4 e 5 completam o ciclo de 5.
        p.skills.answer(id, "q3", "r3")
        advanceUntilIdle()
        p.skills.answer(id, "q4", "r4")
        advanceUntilIdle()
        assertEquals(5, p.interview(id).cycle!!.asked)

        // A 5ª resposta é avaliada, mas a 6ª pergunta fica pendente e não aparece sozinha.
        assertTrue(p.skills.answer(id, "q5", "r5") is SendOutcome.Started)
        advanceUntilIdle()
        val callsAtFive = p.agent.requestCount.get()
        assertTrue(p.interview(id).cycle!!.reachedLimit)
        assertNull(p.interview(id).currentId)
        assertFalse(p.interview(id).exhausted)
        assertTrue(p.interview(id).pendingByImpact.any { it.id == "q6" })

        // Só Nova rodada por toque explícito inicia a 6ª pergunta.
        assertTrue(p.skills.newRound(id, "Nova rodada") is SendOutcome.Started)
        advanceUntilIdle()
        assertEquals(callsAtFive + 1, p.agent.requestCount.get())
        assertEquals("q6", p.interview(id).currentId)
        assertEquals(1, p.interview(id).cycle!!.asked)
        p.kill()
    }

    /** Sem lacuna depois da 5ª resposta, a entrevista termina em vez de oferecer outra rodada. */
    @Test
    fun cps12FifthAnswerEndsTheInterviewWhenNothingIsMissing() = runTest {
        val p = Process(this, Disk()).apply { boot() }
        val id = p.open()
        p.replies(ask("q1"), ask("q2"), ask("q3"), ask("q4"), ask("q5"), """{"next":null,"done":true}""")
        p.skills.start(id, BuiltInSkills.QUESTIONNAIRE, "Compartilhar documentos", "")
        advanceUntilIdle()
        (1..5).forEach {
            p.skills.answer(id, "q$it", "r$it")
            advanceUntilIdle()
        }
        assertTrue(p.interview(id).exhausted)
        p.kill()
    }

    /** CPS11: sincronizar entrevistas, experimento sem evidência, fechar/reabrir com decisão vazia, adiar, avançar 2x sem duplicar. */
    @Test
    fun cps11AssessIdeaPreservesEmptyDecisionDeferCreatesNothingAndAdvanceTwiceReopensSameSpec() = runTest {
        val disk = Disk()
        val first = Process(this, disk).apply { boot() }
        val id = first.open()
        first.replies(
            """
            {
              "assessment": {
                "facts": [
                  {"text": "Entrevistas ficam salvas no aparelho SEGREDO", "source": "Histórico local"},
                  {"text": "Todo mundo quer nuvem", "source": ""}
                ],
                "assumptions": ["Troca frequente de aparelho"],
                "gaps": ["Sem evidência de demanda"],
                "experiment": {"action": "Contar exportações por 2 semanas", "abandon": "Menos de 3 usos"},
                "recommendation": "experimentar",
                "verdict": "avancar"
              },
              "next": null,
              "done": true,
              "summary": "Falta evidência de demanda."
            }
            """.trimIndent(),
        )
        first.skills.start(id, BuiltInSkills.ASSESS, "Sincronizar entrevistas", "")
        advanceUntilIdle()
        val initial = first.interview(id).assessment!!
        assertNull(initial.verdict)
        assertEquals(AssessmentVerdict.Experimentar, initial.recommendation)
        assertTrue(initial.facts.single().text.contains("***"))
        assertFalse("SEGREDO" in disk.meta.values.joinToString())
        assertTrue("Todo mundo quer nuvem" in initial.assumptions)
        assertNull(first.skills.openSpecificationFromAssessment(id))
        val callsAfterAssess = first.agent.requestCount.get()
        first.kill()

        // Fechar e reabrir com decisão vazia mantém a revisão sem enviar nada.
        val second = Process(this, disk).apply { boot() }
        assertTrue(second.store.load(id))
        assertEquals(0, second.agent.requestCount.get())
        assertNull(second.interview(id).assessment!!.verdict)
        assertEquals("Contar exportações por 2 semanas", second.interview(id).assessment!!.experiment!!.action)

        // Adiar registra localmente sem criar especificação nem tarefas nem chamadas de rede.
        assertEquals(SendOutcome.LocalOnly, second.skills.recordAssessmentVerdict(id, AssessmentVerdict.Adiar, "Aguardar dados SEGREDO"))
        assertEquals(AssessmentVerdict.Adiar, second.interview(id).assessment!!.verdict)
        assertEquals("Aguardar dados ***", second.interview(id).assessment!!.reason)
        assertNull(second.skills.openSpecificationFromAssessment(id))
        assertEquals(1, second.store.sessions.value.size)
        assertEquals(0, second.agent.requestCount.get())

        // Avançar oferece abrir Planejar manualmente; abrir duas vezes reabre a mesma especificação.
        assertEquals(SendOutcome.LocalOnly, second.skills.recordAssessmentVerdict(id, AssessmentVerdict.Avancar, "Demanda confirmada"))
        assertEquals(1, second.store.sessions.value.size)
        val specId1 = second.skills.openSpecificationFromAssessment(id)
        assertNotNull(specId1)
        assertEquals(2, second.store.sessions.value.size)
        assertEquals(BuiltInSkills.PLAN, second.session(specId1!!).skill?.id)
        assertEquals(0, second.agent.requestCount.get())

        // Voltar para a sessão original e avançar de novo reabre a mesma especificação.
        second.store.select(id)
        val specId2 = second.skills.openSpecificationFromAssessment(id)
        assertEquals(specId1, specId2)
        assertEquals(2, second.store.sessions.value.size)
        assertEquals(specId1, second.store.currentSessionId.value)
        assertEquals(0, second.agent.requestCount.get())
        assertEquals(1, callsAfterAssess)
        second.kill()
    }

    /** CPS13: sincronizar rapidamente mesmo offline -> prazo e reconexão; reavaliar envia só afetados; exportar leva pendências. */
    @Test
    fun cps13QualityReviewChecksQuotesReevaluatesOnlyAffectedAndExportsPending() = runTest {
        val disk = Disk()
        val p = Process(this, disk).apply { boot() }
        val id = p.open()
        p.replies(
            """
            {
              "findings": [
                {
                  "id": "prazo",
                  "kind": "ausencia",
                  "domain": "criterios",
                  "why": "Falta definir prazo máximo.",
                  "question": "Qual o prazo máximo após reconectar?"
                },
                {
                  "id": "reconexao",
                  "kind": "ambiguidade",
                  "domain": "excecoes",
                  "quote": "mesmo offline",
                  "why": "Falta condição de reconexão.",
                  "question": "Qual a condição de reconexão?"
                }
              ],
              "next": null,
              "done": true,
              "summary": "Revisão concluída."
            }
            """.trimIndent(),
            """{"resolved":["prazo"],"next":null,"done":true,"summary":"Prazo resolvido."}""",
        )
        p.skills.start(id, BuiltInSkills.QUALITY_REVIEW, "Sincronizar rapidamente mesmo offline", "")
        advanceUntilIdle()
        assertEquals("Sincronizar rapidamente mesmo offline", p.interview(id).goal)
        assertEquals(listOf("prazo", "reconexao"), p.interview(id).pendingFindings.map { it.id })

        // Inaplicável sem motivo é recusado.
        assertEquals(SendOutcome.EmptyText, p.skills.markFindingInapplicable(id, "reconexao", "  "))

        // Reavaliar envia apenas o achado afetado ("prazo"), sem reenviar "reconexao".
        assertTrue(p.skills.reevaluateFindings(id, listOf("prazo"), "Prazo informado: até 30s após reconectar") is SendOutcome.Started)
        advanceUntilIdle()
        val sentSystem = p.system()
        assertTrue("[prazo]" in sentSystem)
        assertFalse("[reconexao]" in sentSystem)

        // Alerta correspondente ("prazo") removido das pendências; "reconexao" segue pendente e vai na exportação.
        assertEquals(FindingStatus.Corrigido, p.interview(id).findings.first { it.id == "prazo" }.status)
        assertEquals(listOf("reconexao"), p.interview(id).pendingFindings.map { it.id })
        val exported = p.interview(id).exportPromptWithPendingFindings("Pendências")
        assertTrue(exported.contains("Qual a condição de reconexão?"))
        assertFalse(exported.contains("Qual o prazo máximo após reconectar?"))

        // Corrigir aplica máscara antes de gravar e nunca envia sozinho.
        val callsBeforeFix = p.agent.requestCount.get()
        assertEquals(
            SendOutcome.LocalOnly,
            p.skills.fixFinding(id, "reconexao", "Sincronizar em até 30s após reconectar SEGREDO"),
        )
        assertEquals(callsBeforeFix, p.agent.requestCount.get())
        assertEquals("Sincronizar em até 30s após reconectar ***", p.interview(id).goal)
        assertFalse("SEGREDO" in disk.meta.values.joinToString())
        p.kill()
    }

    /** CPS14: perda da última resposta após reiniciar; sem log causa incerta; recusar encerra sem despacho; só teste posterior não prova regressão. */
    @Test
    fun cps14InvestigateBugKeepsUncertainWithoutLogRejectEndsWithoutDispatchAndOnlyAfterHasNoRegressionProof() = runTest {
        val disk = Disk()
        val p = Process(this, disk).apply { boot() }
        val id = p.open()
        p.replies(
            """
            {
              "bug": {
                "version": "1.4.0",
                "environment": "Android 15 SEGREDO",
                "steps": "1. Enviar mensagem\n2. Reiniciar o app",
                "expected": "Última resposta preservada",
                "observed": "Última resposta sumiu após reiniciar",
                "frequency": "sempre",
                "diagnosis": {
                  "evidence": [],
                  "hypothesis": "Gravação assíncrona perdida ao fechar",
                  "rival": "Sessão em modo privado",
                  "certain": true,
                  "collect": ["Capturar log do encerramento"]
                },
                "approved": true
              },
              "next": null,
              "done": true,
              "summary": "Diagnóstico preliminar sem log."
            }
            """.trimIndent(),
        )
        p.skills.start(id, BuiltInSkills.INVESTIGATE_BUG, "Perda da última resposta após reiniciar", "")
        advanceUntilIdle()
        val bug = p.interview(id).bug!!
        assertEquals("Android 15 ***", bug.environment)
        assertFalse("SEGREDO" in disk.meta.values.joinToString())
        // Sem log/evidência, causa permanece incerta e modelo não pode aprovar.
        assertFalse(bug.diagnosis!!.certain)
        assertFalse(bug.approved)
        assertNull(p.skills.bugFixPrompt(id))

        // Recusar encerra localmente sem despacho nem chamadas de rede.
        val callsBeforeReject = p.agent.requestCount.get()
        assertEquals(SendOutcome.LocalOnly, p.skills.approveBugDiagnosis(id, approved = false))
        assertEquals(callsBeforeReject, p.agent.requestCount.get())
        assertEquals(InterviewStatus.Done, p.interview(id).status)
        assertFalse(p.interview(id).bug!!.approved)
        assertNull(p.skills.bugFixPrompt(id))

        // Com aprovação e teste só posterior, relatório permanece sem prova de regressão.
        assertEquals(SendOutcome.LocalOnly, p.skills.approveBugDiagnosis(id, approved = true))
        assertEquals(
            SendOutcome.LocalOnly,
            p.skills.recordBugProof(id, before = null, after = RegressionProof("Android 15 · build 1.4.0", "pass")),
        )
        assertFalse(p.interview(id).bug!!.regressionProven)
        val promptAfterOnly = p.skills.bugFixPrompt(id)!!
        assertTrue(promptAfterOnly.contains("Sem prova de regressão"))
        assertEquals(callsBeforeReject, p.agent.requestCount.get())

        // Com falha antes e sucesso depois na mesma configuração, regressão fica comprovada.
        assertEquals(
            SendOutcome.LocalOnly,
            p.skills.recordBugProof(id, before = RegressionProof("Android 15 · build 1.4.0", "fail")),
        )
        assertTrue(p.interview(id).bug!!.regressionProven)
        assertTrue(p.skills.bugFixPrompt(id)!!.contains("Prova de regressão confirmada"))
        assertEquals(callsBeforeReject, p.agent.requestCount.get())
        p.kill()
    }

    @Test
    fun privateModeWritesNothingToDiskAcrossS11S13S14() = runTest {
        val disk = Disk()
        val p = Process(this, disk).apply { boot() }
        val id = p.open(private = true)
        p.replies(
            """{"assessment":{"facts":[{"text":"F","source":"S"}],"recommendation":"avancar"},"next":null,"done":true}""",
            """{"findings":[{"id":"p","kind":"ausencia","domain":"c","why":"w","question":"q?"}],"next":null,"done":true}""",
            """{"bug":{"steps":"1. a","observed":"b","diagnosis":{"evidence":["e"],"hypothesis":"h","certain":true}},"next":null,"done":true}""",
        )
        p.skills.start(id, BuiltInSkills.ASSESS, "ideia privada", "")
        advanceUntilIdle()
        p.skills.recordAssessmentVerdict(id, AssessmentVerdict.Avancar, "ok")
        val specId = p.skills.openSpecificationFromAssessment(id)
        assertNotNull(specId)
        assertTrue(p.session(specId!!).isPrivate)

        p.skills.start(id, BuiltInSkills.QUALITY_REVIEW, "", "revisar")
        advanceUntilIdle()
        p.skills.fixFinding(id, "p", "ideia privada com prazo")

        p.skills.start(id, BuiltInSkills.INVESTIGATE_BUG, "", "investigar")
        advanceUntilIdle()
        p.skills.approveBugDiagnosis(id, true)
        p.skills.recordBugProof(id, RegressionProof("cfg", "fail"), RegressionProof("cfg", "pass"))

        assertTrue(disk.meta.isEmpty())
        assertTrue(disk.rows.isEmpty())
        p.kill()
    }
}
