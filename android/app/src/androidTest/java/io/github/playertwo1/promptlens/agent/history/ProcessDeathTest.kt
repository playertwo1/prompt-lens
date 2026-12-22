package io.github.playertwo1.promptlens.agent.history

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.PromptLensApp
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.FakeAgent
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.agent.ProviderRegistry
import io.github.playertwo1.promptlens.agent.SendOutcome
import io.github.playertwo1.promptlens.simulatedAgent
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Prova com morte real do processo, em duas execuções:
 * 1. `-e morte antes` deixa a resposta B em andamento e espera; quem roda mata com `am force-stop`.
 * 2. `-e morte depois` confere o que voltou e conclui C.
 */
@RunWith(AndroidJUnit4::class)
class ProcessDeathTest {
    private val stage = InstrumentationRegistry.getArguments().getString("morte")
    private val app get() = InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as PromptLensApp
    private val store get() = app.graph.sessions
    private val ref = AccountRef(ProviderRegistry.SIMULATED_PROVIDER_ID, FakeAgent.ACCOUNT_ID)

    private fun waitFor(id: String, condition: (List<MessageState>) -> Boolean) = runBlocking {
        withTimeout(20_000) { store.sessions.first { all -> all.first { it.id == id }.messages.map { it.state }.let(condition) } }
    }

    private fun ready() = runBlocking {
        withTimeout(20_000) { store.historyStatus.first { it != HistoryStatus.Loading } }
        simulatedAgent().connect { }
    }

    @Test
    fun before() {
        assumeTrue(stage == "antes")
        ready()
        store.sessions.value.forEach { store.deleteSession(it.id) }
        fun open(project: String, isPrivate: Boolean = false) =
            store.createSession(ref, "simulado-padrao", "Simulado padrão", project, project, isPrivate)!!
        fun complete(id: String, text: String) {
            simulatedAgent().enqueue(FakeAgent.Script.success("resposta de $text", chunks = 1, delayMs = 5))
            assertTrue(store.send(id, text) is SendOutcome.Started)
            waitFor(id) { it.isNotEmpty() && it.all { s -> s == MessageState.Completed } }
        }
        complete(open("Boreal"), "outra do Boreal")
        complete(open("Atlas"), "segunda do Atlas")
        complete(open("Atlas", isPrivate = true), PRIVATE_MARKER)
        val main = open("Atlas")
        complete(main, "A")
        simulatedAgent().enqueue(FakeAgent.Script.hang(partial = "trecho de B inacabado"))
        store.send(main, "B")
        // Fica transmitindo até o processo ser morto por fora.
        Thread.sleep(60_000)
    }

    @Test
    fun after() {
        assumeTrue(stage == "depois")
        ready()
        val restored = store.sessions.value
        assertEquals(listOf("Atlas", "Atlas", "Boreal"), restored.mapNotNull { it.projectName }.sorted())
        assertFalse(restored.any { it.isPrivate })
        val files = app.noBackupFilesDir.listFiles().orEmpty().filter { it.name.startsWith(SqliteSessionRepository.FILE_NAME) }
        assertTrue(files.isNotEmpty())
        assertFalse(files.any { PRIVATE_MARKER in String(it.readBytes(), Charsets.ISO_8859_1) })

        val main = restored.first { it.title == "A" }.id
        runBlocking { assertTrue(store.load(main)) }
        val back = store.sessions.value.first { it.id == main }.messages
        // A última palavra pode ser um segredo pela metade: ela nunca vai ao disco.
        assertEquals(listOf("A", "resposta de A", "B", "trecho de B "), back.map { it.text })
        assertEquals(MessageState.Interrupted, back.last().state)
        assertEquals(0, simulatedAgent().requestCount.get())

        simulatedAgent().enqueue(FakeAgent.Script.success("resposta de C", chunks = 1, delayMs = 5))
        assertTrue(store.send(main, "C") is SendOutcome.Started)
        waitFor(main) { it.size == 6 && it.last() == MessageState.Completed }
        assertEquals(1, simulatedAgent().requestCount.get())
        assertEquals(listOf("A", "resposta de A", "C"), simulatedAgent().receivedRequests.single().history.map { it.text })
    }

    private companion object {
        const val PRIVATE_MARKER = "MARCADOR-PRIVADO-7f3a"
    }
}
