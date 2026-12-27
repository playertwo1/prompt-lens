package io.github.playertwo1.promptlens.agent.codex

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.agent.PrepareOutcome
import io.github.playertwo1.promptlens.agent.SendOutcome
import io.github.playertwo1.promptlens.agent.SessionStore
import io.github.playertwo1.promptlens.agent.assertEquals
import io.github.playertwo1.promptlens.agent.assertIs
import io.github.playertwo1.promptlens.agent.assertTrue
import io.github.playertwo1.promptlens.codex.CodexAccount
import io.github.playertwo1.promptlens.codex.CodexEndpoints
import io.github.playertwo1.promptlens.codex.CodexTokens
import io.github.playertwo1.promptlens.editor.Attachment
import io.github.playertwo1.promptlens.editor.AttachmentKind
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.SocketPolicy
import org.junit.After
import org.junit.Before
import org.junit.Test
import java.net.InetAddress

/**
 * A8.5 na JVM com o servidor local MockWebServer (mesmo servidor de testes do módulo :codex):
 * queda antes dos cabeçalhos, no meio do fluxo e depois do fim.
 */
class NetworkDropResendTest {
    private lateinit var server: MockWebServer
    private lateinit var vault: MemoryVault
    private lateinit var adapter: CodexAdapter
    private lateinit var scope: CoroutineScope
    private lateinit var store: SessionStore
    private val accountId = "conta-rede"
    private val ref = AccountRef(CodexAdapter.PROVIDER_ID, accountId)

    @Before
    fun setUp() {
        server = MockWebServer().apply { start(InetAddress.getByName("127.0.0.1"), 0) }
        vault = MemoryVault()
        val base = "http://127.0.0.1:${server.port}"
        val endpoints = CodexEndpoints(
            authorize = "$base/authorize",
            token = "$base/token",
            revocation = "$base/revoke",
            jwks = "$base/jwks",
            issuer = base,
            apiBase = "$base/v1",
            allowInsecureForTests = true,
        )
        adapter = CodexAdapter(vault, endpoints, OkHttpClient())
        runBlocking {
            vault.save(
                CodexAccount(accountId, "cliente-1", "Ana", "ana@exemplo.invalido"),
                CodexTokens("acesso", "refresh", null, System.currentTimeMillis() + 3_600_000L),
            )
            adapter.restoreAccounts()
        }
        scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        store = SessionStore(scope = scope, adapters = listOf(adapter), redact = { it })
    }

    @After
    fun tearDown() {
        scope.cancel()
        server.shutdown()
    }

    private fun awaitIdle(sessionId: String) {
        val deadline = System.currentTimeMillis() + 5_000L
        while (System.currentTimeMillis() < deadline) {
            val s = store.sessions.value.firstOrNull { it.id == sessionId }
            if (s != null && s.activeRequestId == null) return
            Thread.sleep(10)
        }
        error("Tempo esgotado aguardando fim do turno")
    }

    @Test
    fun dropBeforeHeadersNeverAutoResendsAndPreservesDraft() {
        server.enqueue(MockResponse().setSocketPolicy(SocketPolicy.DISCONNECT_AT_START))
        val fullSse = buildString {
            append("data: {\"type\":\"response.output_text.delta\",\"delta\":\"Recuperado\"}\n\n")
            append("data: {\"type\":\"response.completed\",\"response\":{\"output_text\":\"Recuperado\"}}\n\n")
        }
        server.enqueue(
            MockResponse()
                .setHeader("Content-Type", "text/event-stream")
                .setBody(fullSse),
        )
        val id = store.createSession(ref, "gpt-test", "GPT Test")!!
        val body = "conteudo_antes_headers"
        store.addDraftAttachment(id, 0L, Attachment("a1", "nota.txt", AttachmentKind.File, body))
        val prepared = runBlocking { (store.prepareSend(id, "ola") as PrepareOutcome.Ready).prepared }
        assertIs<SendOutcome.Started>(runBlocking { store.confirmPreparedSend(prepared) })
        awaitIdle(id)

        assertEquals(1, server.requestCount)
        val assistant = store.sessions.value.first { it.id == id }.messages.last { it.role == AgentRole.Assistant }
        assertTrue(assistant.state is MessageState.Failed || assistant.state == MessageState.Uncertain)

        // Falha antes do envio preserva o payload e permite "Tentar de novo" por toque, sem duplicar.
        assertIs<SendOutcome.Started>(store.resend(id))
        awaitIdle(id)

        assertEquals(2, server.requestCount)
        server.takeRequest()
        val req2Body = server.takeRequest().body.readUtf8()
        assertTrue(req2Body.contains(body))

        val sessionAfterRetry = store.sessions.value.first { it.id == id }
        assertEquals(2, sessionAfterRetry.messages.size)
        assertEquals(MessageState.Completed, sessionAfterRetry.messages.last().state)
        assertEquals("Recuperado", sessionAfterRetry.messages.last().text)
    }

    @Test
    fun dropMidStreamMarksUncertainAndExplicitResendSendsSamePayloadWithoutDuplicating() {
        val partialSse = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Parcial\"}\n\n"
        server.enqueue(
            MockResponse()
                .setHeader("Content-Type", "text/event-stream")
                .setBody(partialSse)
                .setSocketPolicy(SocketPolicy.DISCONNECT_DURING_RESPONSE_BODY),
        )
        val fullSse = buildString {
            append("data: {\"type\":\"response.output_text.delta\",\"delta\":\"Resposta completa\"}\n\n")
            append("data: {\"type\":\"response.completed\",\"response\":{\"output_text\":\"Resposta completa\"}}\n\n")
        }
        server.enqueue(
            MockResponse()
                .setHeader("Content-Type", "text/event-stream")
                .setBody(fullSse),
        )

        val id = store.createSession(ref, "gpt-test", "GPT Test")!!
        val body = "CONTEUDO_REDE_MID_STREAM"
        store.addDraftAttachment(id, 0L, Attachment("a1", "rede.txt", AttachmentKind.File, body))
        val prepared = runBlocking { (store.prepareSend(id, "analise") as PrepareOutcome.Ready).prepared }
        assertIs<SendOutcome.Started>(runBlocking { store.confirmPreparedSend(prepared) })
        awaitIdle(id)

        val sessionAfterDrop = store.sessions.value.first { it.id == id }
        assertEquals(1, server.requestCount)
        assertEquals(MessageState.Uncertain, sessionAfterDrop.messages.last().state)

        // Só reenvia por toque explícito (resend).
        assertIs<SendOutcome.Started>(store.resend(id))
        awaitIdle(id)

        assertEquals(2, server.requestCount)
        server.takeRequest()
        val req2Body = server.takeRequest().body.readUtf8()
        assertTrue(req2Body.contains(body))

        val sessionAfterResend = store.sessions.value.first { it.id == id }
        assertEquals(2, sessionAfterResend.messages.size)
        assertEquals(MessageState.Completed, sessionAfterResend.messages.last().state)
        assertEquals("Resposta completa", sessionAfterResend.messages.last().text)
    }

    @Test
    fun dropAfterCompletedEndStillCompletesCleanly() {
        val fullSse = buildString {
            append("data: {\"type\":\"response.output_text.delta\",\"delta\":\"Fim ok\"}\n\n")
            append("data: {\"type\":\"response.completed\",\"response\":{\"output_text\":\"Fim ok\"}}\n\n")
        }
        server.enqueue(
            MockResponse()
                .setHeader("Content-Type", "text/event-stream")
                .setBody(fullSse)
                .setSocketPolicy(SocketPolicy.DISCONNECT_AT_END),
        )
        val id = store.createSession(ref, "gpt-test", "GPT Test")!!
        assertIs<SendOutcome.Started>(store.send(id, "oi"))
        awaitIdle(id)

        val session = store.sessions.value.first { it.id == id }
        assertEquals(MessageState.Completed, session.messages.last().state)
        assertEquals("Fim ok", session.messages.last().text)
    }
}
