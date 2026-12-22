package io.github.playertwo1.promptlens.skills

import io.github.playertwo1.promptlens.agent.AccountRef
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
import io.github.playertwo1.promptlens.agent.ChatMessage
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
        override fun delete(sessionId: String) { meta.remove(sessionId); rows.remove(sessionId) }
        override fun deleteOlderThan(cutoff: Long) = Unit
        override fun search(query: String) = emptySet<String>()
    }

    private class SkillFile : LibraryFile {
        var bytes: ByteArray? = null
        override fun read() = bytes
        override fun write(bytes: ByteArray) { this.bytes = bytes }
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
        suspend fun boot() { catalog.load(); store.restoreHistory(0) }
        fun open(private: Boolean = false) = store.createSession(ref, "simulado-padrao", "Simulado", isPrivate = private)!!
        fun session(id: String) = store.sessions.value.first { it.id == id }
        fun interview(id: String) = session(id).interview!!
        fun replies(vararg texts: String) = agent.enqueue(*texts.map { Script.success(it) }.toTypedArray())
        fun system() = agent.receivedRequests.last().system.orEmpty()
        fun kill() = scope.cancel()
    }

    private fun ask(id: String, options: String = "", depends: String = "", gaps: String = "") =
        """{"gaps":[$gaps],"next":{"id":"$id","question":"$id?","recommendation":"R","options":[$options],"dependsOn":[$depends]},"done":false}"""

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
}
