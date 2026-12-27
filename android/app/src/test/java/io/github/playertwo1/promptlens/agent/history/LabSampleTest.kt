package io.github.playertwo1.promptlens.agent.history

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
import io.github.playertwo1.promptlens.agent.SessionStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Amostra do E0: Atlas, Boreal, duas contas sintéticas e uma conversa privada. Sem rede e sem dados reais. */
@OptIn(ExperimentalCoroutinesApi::class)
class LabSampleTest {
    private class LabAdapter(refs: List<AccountRef>, private val trace: MutableList<String>) : AgentAdapter {
        override val providerId = "simulado"
        override val displayName = "Laboratório"
        override val accounts = MutableStateFlow(
            refs.map { AgentAccount(it, it.accountId, null, setOf(Capability.Conversation), AccountStatus.Ready) },
        )
        override suspend fun connect(reauth: AccountRef?, openBrowser: (String) -> Unit) = ConnectResult.Cancelled
        override suspend fun disconnect(ref: AccountRef) = DisconnectResult.LocalOnly
        override suspend fun models(ref: AccountRef) = listOf(AgentModel("lab-1", "Lab 1"))
        override fun send(request: AgentRequest) = flow {
            trace += "envio ${request.account.accountId}/${request.account.organizationId} ${request.history.map { it.text }}"
            emit(AgentEvent.Started)
            emit(AgentEvent.Delta("eco: "))
            emit(AgentEvent.Completed("eco: ${request.history.last().text}"))
        }
    }

    private class TraceRepository(private val trace: MutableList<String>) : SessionRepository {
        val saved = LinkedHashMap<String, ChatSession>()
        override fun open() = HistoryStatus.Ready
        override fun index() = saved.values.map { it.copy(messages = emptyList(), loaded = false) }
        override fun messages(sessionId: String) = saved.getValue(sessionId).messages
        override fun save(session: ChatSession, changed: List<IndexedValue<ChatMessage>>) {
            trace += "gravação ${session.projectName} ${changed.map { "${it.index}:${it.value.state}:${it.value.text}" }}"
            saved[session.id] = session
        }
        override fun delete(sessionId: String) {
            saved.remove(sessionId)
        }
        override fun deleteOlderThan(cutoff: Long) = Unit
        override fun search(query: String) = emptySet<String>()
    }

    private fun runLab(): List<String> {
        val trace = mutableListOf<String>()
        runTest {
            val lab = ContractFixturesTest.root().getValue("lab").jsonObject
            val refs = lab.getValue("accounts").jsonArray.map { it.jsonObject }.map {
                AccountRef(it.str("provider"), it.str("account"), it.strOrNull("organization"))
            }
            val projects = lab.getValue("projects").jsonArray.map { it.jsonObject }
            val marker = lab.str("privateMarker")
            val dispatcher = StandardTestDispatcher(testScheduler)
            val scope = CoroutineScope(dispatcher + Job())
            val repository = TraceRepository(trace)
            fun process() = SessionStore(
                scope = scope,
                adapters = listOf(LabAdapter(refs, trace)),
                redact = { it },
                newId = generateSequence(1) { it + 1 }.map { "id-$it" }.iterator()::next,
                clock = { testScheduler.currentTime },
                history = SessionHistory(repository, scope, { it }, dispatcher, clock = { testScheduler.currentTime }),
            )
            suspend fun SessionStore.talk(ref: AccountRef, project: JsonObject, text: String, isPrivate: Boolean = false) {
                val id = createSession(ref, "lab-1", "Lab 1", project.str("id"), project.str("name"), isPrivate)!!
                send(id, text)
                testScheduler.advanceUntilIdle()
            }
            val before = process()
            before.restoreHistory(0)
            before.talk(refs[0], projects[0], "filtros do Atlas")
            before.talk(refs[1], projects[1], "métricas do Boreal")
            before.talk(refs[0], projects[0], marker, isPrivate = true)
            trace += "antes ${before.sessions.value.map { it.projectName to it.isPrivate }}"
            val after = process()
            after.restoreHistory(0)
            scope.cancel()
            trace += "depois ${after.sessions.value.map { it.projectName to it.accountName }}"
        }
        return trace
    }

    @Test
    fun theSameSampleGivesTheSameEventsAndThePrivateOneIsNeverStored() {
        val first = runLab()
        assertEquals(first, runLab())
        val marker = ContractFixturesTest.root().getValue("lab").jsonObject.str("privateMarker")
        // O provedor recebe o turno privado; o disco, não.
        assertEquals(1, first.count { it.startsWith("envio") && marker in it })
        assertFalse(first.any { it.startsWith("gravação") && marker in it })
        assertEquals(3, first.count { it.startsWith("envio") })
        assertTrue(first.last().contains("Atlas") && first.last().contains("Boreal"))
    }
}
