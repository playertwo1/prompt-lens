package io.github.playertwo1.promptlens.agent.history

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.ChatMessage
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.FakeAgent
import io.github.playertwo1.promptlens.agent.FakeAgent.Script
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.agent.ProviderRegistry
import io.github.playertwo1.promptlens.agent.SendOutcome
import io.github.playertwo1.promptlens.agent.SessionStore
import io.github.playertwo1.promptlens.agent.autonomy.AutonomyMode
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class SessionHistoryTest {
    private val ref = AccountRef(ProviderRegistry.SIMULATED_PROVIDER_ID, FakeAgent.ACCOUNT_ID)
    private var ids = 0

    /** Disco simulado: guarda o mesmo JSON que o SQLite guardaria e sobrevive a um "processo". */
    private class Disk : SessionRepository {
        val meta = LinkedHashMap<String, Pair<String, String?>>()
        val rows = HashMap<String, java.util.TreeMap<Int, String>>()
        var failWrites = false
        var writes = 0
        var onSave: () -> Unit = {}
        var openStatus: HistoryStatus = HistoryStatus.Ready

        override fun open() = openStatus
        override fun index() = meta.values.map { (json, state) ->
            (SessionCodec.decodeMeta(json) as Decoded.Ok).value.copy(storedLastState = SessionCodec.decodeState(state))
        }
        override fun messages(sessionId: String) = rows[sessionId].orEmpty().values.mapNotNull(SessionCodec::decodeMessage)
        override fun save(session: ChatSession, changed: List<IndexedValue<ChatMessage>>) {
            if (failWrites) throw IOException("sem espaço")
            writes++
            meta[session.id] = SessionCodec.encodeMeta(session) to session.lastState?.let(SessionCodec::encodeState)
            val target = rows.getOrPut(session.id) { java.util.TreeMap() }
            changed.forEach { (seq, message) -> target[seq] = SessionCodec.encodeMessage(message) }
            onSave()
        }
        override fun delete(sessionId: String) {
            if (failWrites) throw IOException("sem espaço")
            meta.remove(sessionId); rows.remove(sessionId)
        }
        override fun deleteOlderThan(cutoff: Long) = if (failWrites) throw IOException("sem espaço") else index().filter { it.updatedAt < cutoff && !it.favorite }.forEach { delete(it.id) }
        override fun search(query: String) = index().filter { session ->
            foldForSearch(query).let { q -> q in foldForSearch(session.title) || messages(session.id).any { q in foldForSearch(it.text) } }
        }.map { it.id }.toSet()

        fun dump() = meta.toString() + rows.toString()
    }

    /** Um processo do app. [kill] derruba tudo sem dar tempo de gravar mais nada. */
    private inner class Process(test: TestScope, disk: Disk, val agent: FakeAgent = FakeAgent().apply { clearScripts() }) {
        private val scope = CoroutineScope(StandardTestDispatcher(test.testScheduler) + Job())
        val store = SessionStore(
            scope = scope,
            adapters = listOf(agent),
            redact = { it.replace("SEGREDO", "***") },
            newId = { "id-${++ids}" },
            clock = { test.testScheduler.currentTime },
            history = SessionHistory(
                repository = disk,
                scope = scope,
                mask = { it.replace("SEGREDO", "***") },
                dispatcher = StandardTestDispatcher(test.testScheduler),
                clock = { test.testScheduler.currentTime },
            ),
        )
        fun kill() = scope.cancel()
        fun session(id: String) = store.sessions.value.first { it.id == id }
        fun open(project: String? = null, isPrivate: Boolean = false) =
            store.createSession(ref, "simulado-padrao", "Simulado padrão", project, project, isPrivate)!!
    }

    @Test
    fun killedDuringBThenReopenedKeepsAAndCCompleteAndNeverResendsB() = runTest {
        val disk = Disk()
        val first = Process(this, disk)
        first.store.restoreHistory(0)
        first.agent.enqueue(Script.success("resposta A"), Script.hang(partial = "trecho B inteiro"))
        val id = first.open()
        first.store.send(id, "A")
        advanceUntilIdle()
        first.store.send(id, "B")
        advanceTimeBy(2_000)
        first.store.setAutonomy(id, AutonomyMode.Advanced)
        first.kill()

        val second = Process(this, disk)
        second.store.restoreHistory(0)
        assertEquals(id, second.store.currentSessionId.value)
        assertEquals(MessageState.Interrupted, second.session(id).lastState)
        assertEquals(SendOutcome.Busy, second.store.send(id, "cedo demais"))
        assertTrue(second.store.load(id))
        advanceUntilIdle()
        assertEquals(0, second.agent.requestCount.get())
        assertEquals(AutonomyMode.Supervised, second.session(id).autonomy)
        assertEquals("trecho B ", second.session(id).messages.last().text)

        second.agent.enqueue(Script.success("resposta C"))
        assertTrue(second.store.send(id, "C") is SendOutcome.Started)
        advanceUntilIdle()

        assertEquals(1, second.agent.requestCount.get())
        assertEquals(listOf("A", "resposta A", "C"), second.agent.receivedRequests.single().history.map { it.text })
        assertEquals(
            listOf("A" to true, "resposta A" to true, "B" to false, "trecho B " to false, "C" to true, "resposta C" to true),
            second.session(id).messages.map { it.text to (it.state == MessageState.Completed) },
        )
        second.kill()
    }

    @Test
    fun theUserTurnIsOnDiskBeforeTheNetworkIsUsed() = runTest {
        val disk = Disk()
        val process = Process(this, disk)
        process.store.restoreHistory(0)
        var requestsAtFirstSave = -1
        disk.onSave = { if (requestsAtFirstSave < 0) requestsAtFirstSave = process.agent.requestCount.get() }
        val id = process.open()
        process.store.send(id, "gravar antes")
        advanceUntilIdle()

        assertEquals(0, requestsAtFirstSave)
        assertEquals(1, process.agent.requestCount.get())
        process.kill()
    }

    @Test
    fun withoutSpaceNothingIsSentAndTheConversationRecoversAfterwards() = runTest {
        val disk = Disk()
        val process = Process(this, disk)
        process.store.restoreHistory(0)
        val id = process.open()
        disk.failWrites = true
        process.store.send(id, "sem espaço")
        advanceUntilIdle()

        assertEquals(0, process.agent.requestCount.get())
        assertEquals(MessageState.Failed(AgentFailure.StorageUnavailable), process.session(id).messages.last().state)
        assertEquals(HistoryStatus.WriteFailed, process.store.historyStatus.value)

        disk.failWrites = false
        assertTrue(process.store.resend(id) is SendOutcome.Started)
        advanceUntilIdle()
        assertEquals(MessageState.Completed, process.session(id).messages.last().state)
        assertEquals(HistoryStatus.Ready, process.store.historyStatus.value)
        process.kill()
    }

    @Test
    fun projectsStayApartAndThePrivateConversationLeavesNoTrace() = runTest {
        val disk = Disk()
        val first = Process(this, disk)
        first.store.restoreHistory(0)
        val ids = listOf("Atlas", "Atlas", "Boreal").mapIndexed { i, project ->
            first.open(project).also { first.store.send(it, "assunto $i") }
        }
        val secret = first.open("Atlas", isPrivate = true)
        first.store.send(secret, "MARCADOR-PRIVADO")
        first.store.setFavorite(secret, true)
        advanceUntilIdle()
        first.kill()
        assertFalse("MARCADOR-PRIVADO" in disk.dump())
        assertFalse(secret in disk.dump())

        val second = Process(this, disk)
        second.store.restoreHistory(0)
        ids.forEach { second.store.load(it) }
        assertEquals(ids.toSet(), second.store.sessions.value.map { it.id }.toSet())
        assertEquals(listOf("Atlas", "Atlas", "Boreal"), ids.map { second.session(it).projectId })
        assertEquals(listOf("assunto 0", "assunto 1", "assunto 2"), ids.map { second.session(it).messages.first().text })
        assertEquals(setOf(ids[2]), second.store.searchHistory("ASSUNTO 2"))
        assertEquals(emptySet<String>(), second.store.searchHistory("MARCADOR"))
        second.kill()
    }

    @Test
    fun secretsEchoedByTheModelAreMaskedOnDisk() = runTest {
        val disk = Disk()
        val process = Process(this, disk)
        process.store.restoreHistory(0)
        process.agent.enqueue(Script.success("sua chave é SEGREDO"))
        process.store.send(process.open(), "SEGREDO aqui")
        advanceUntilIdle()
        assertFalse("SEGREDO" in disk.dump())
        process.kill()
    }

    @Test
    fun streamingIsConsolidatedInsteadOfWritingEveryDelta() = runTest {
        val disk = Disk()
        val process = Process(this, disk)
        process.store.restoreHistory(0)
        process.agent.enqueue(Script.success("x".repeat(400), chunks = 100, delayMs = 40))
        process.store.send(process.open(), "longa")
        advanceUntilIdle()
        // 4 s de transmissão com janela de 750 ms: intenção, até seis lotes e o final.
        assertTrue("gravações: ${disk.writes}", disk.writes in 3..9)
        process.kill()
    }

    @Test
    fun retentionRemovesOldConversationsButKeepsFavorites() = runTest {
        val disk = Disk()
        val first = Process(this, disk)
        first.store.restoreHistory(0)
        val old = first.open().also { first.store.send(it, "antiga") }
        val favorite = first.open().also { first.store.send(it, "favorita") }
        advanceUntilIdle()
        first.store.setFavorite(favorite, true)
        advanceTimeBy(8 * 86_400_000L)
        val recent = first.open().also { first.store.send(it, "recente") }
        advanceUntilIdle()
        first.kill()

        val second = Process(this, disk)
        second.store.restoreHistory(7)
        assertEquals(setOf(favorite, recent), second.store.sessions.value.map { it.id }.toSet())
        assertNull(disk.meta[old])
        second.kill()
    }

    @Test
    fun deletingDuringAnAnswerDoesNotBringTheConversationBack() = runTest {
        val disk = Disk()
        val process = Process(this, disk)
        process.store.restoreHistory(0)
        process.agent.enqueue(Script.delayed(5_000))
        val id = process.open()
        process.store.send(id, "vou apagar")
        advanceTimeBy(1_000)
        assertTrue(id in disk.meta)
        process.store.deleteSession(id)
        advanceUntilIdle()
        assertFalse(id in disk.meta)
        process.kill()
    }

    @Test
    fun aDisconnectedAccountOpensReadOnlyAndSwitchingModelIsExplicit() = runTest {
        val disk = Disk()
        val first = Process(this, disk)
        first.store.restoreHistory(0)
        val id = first.open()
        first.store.send(id, "oi")
        advanceUntilIdle()
        first.kill()

        val second = Process(this, disk)
        second.agent.disconnect(ref)
        second.store.restoreHistory(0)
        second.store.load(id)
        assertEquals(2, second.session(id).messages.size)
        assertEquals(SendOutcome.AccountUnavailable, second.store.send(id, "nada sai"))
        assertFalse(second.store.switchTarget(id, ref, "simulado-rapido", "Simulado rápido"))

        second.agent.connect { }
        second.agent.setStatus(AccountStatus.Ready)
        assertTrue(second.store.switchTarget(id, ref, "simulado-rapido", "Simulado rápido"))
        second.store.send(id, "agora vai")
        advanceUntilIdle()
        assertEquals("simulado-rapido", second.agent.receivedRequests.single().model)
        second.kill()
    }

    @Test
    fun aNewerHistoryIsLeftUntouchedAndConversationsStayInMemory() = runTest {
        val disk = Disk().apply { openStatus = HistoryStatus.NewerVersion }
        val process = Process(this, disk)
        process.store.restoreHistory(0)
        val id = process.open()
        process.store.send(id, "só memória")
        advanceUntilIdle()
        assertEquals(MessageState.Completed, process.session(id).messages.last().state)
        assertEquals(0, disk.writes)
        assertEquals(HistoryStatus.NewerVersion, process.store.historyStatus.value)
        process.kill()
    }

    @Test
    fun failedRetentionKeepsTheOldConversationsReadable() = runTest {
        val disk = Disk()
        val first = Process(this, disk)
        first.store.restoreHistory(0)
        val id = first.open()
        first.store.send(id, "antiga")
        advanceUntilIdle()
        first.kill()
        advanceTimeBy(3 * 86_400_000L)

        disk.failWrites = true
        val second = Process(this, disk)
        second.store.restoreHistory(1)
        assertEquals(listOf(id), second.store.sessions.value.map { it.id })
        assertEquals(HistoryStatus.WriteFailed, second.store.historyStatus.value)
        second.kill()
    }

    @Test
    fun deletionRefusedByTheDiskIsReportedAndFinishesLater() = runTest {
        val disk = Disk()
        val process = Process(this, disk)
        process.store.restoreHistory(0)
        val id = process.open()
        val other = process.open()
        process.store.send(id, "apagar")
        process.store.send(other, "manter")
        advanceUntilIdle()

        disk.failWrites = true
        process.store.deleteSession(id)
        advanceUntilIdle()
        assertEquals(HistoryStatus.WriteFailed, process.store.historyStatus.value)
        assertTrue(id in disk.meta)

        disk.failWrites = false
        process.store.setFavorite(other, true)
        advanceUntilIdle()
        assertFalse(id in disk.meta)
        assertEquals(HistoryStatus.Ready, process.store.historyStatus.value)
        process.kill()
    }

    @Test
    fun partialReplyNeverStoresAWordCutInTheMiddle() = runTest {
        val disk = Disk()
        val process = Process(this, disk)
        process.store.restoreHistory(0)
        process.agent.enqueue(Script.hang(partial = "a chave é SEGRE"))
        val id = process.open()
        process.store.send(id, "qual a chave?")
        advanceTimeBy(5_000)
        process.kill()
        assertFalse("SEGRE" in disk.dump())
        assertTrue("a chave é" in disk.dump())
    }
}
