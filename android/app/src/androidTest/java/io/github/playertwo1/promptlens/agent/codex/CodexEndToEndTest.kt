package io.github.playertwo1.promptlens.agent.codex

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentMessage
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.ConnectResult
import io.github.playertwo1.promptlens.agent.DisconnectResult
import io.github.playertwo1.promptlens.codex.Browser
import io.github.playertwo1.promptlens.codex.FakeClock
import io.github.playertwo1.promptlens.codex.FakeOpenAi
import java.io.File
import java.util.UUID
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Ponta a ponta do Codex no emulador, contra o servidor falso local (127.0.0.1). Nada vai à OpenAI: o
 * endpoint de teste só existe no androidTest; o código de produção usa os endpoints HTTPS padrão.
 */
@RunWith(AndroidJUnit4::class)
class CodexEndToEndTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private lateinit var dir: File
    private lateinit var fake: FakeOpenAi
    private lateinit var vault: KeystoreCodexVault
    private lateinit var adapter: CodexAdapter
    private val clock = FakeClock()

    @Before
    fun setUp() {
        dir = File(context.noBackupFilesDir, "e2e-${UUID.randomUUID()}")
        fake = FakeOpenAi(clock)
        vault = KeystoreCodexVault(dir)
        adapter = CodexAdapter(vault, fake.endpoints(), clock = clock)
    }

    @After
    fun tearDown() {
        fake.close()
        dir.deleteRecursively()
    }

    /** Navegador de teste: abre o authorize em outra thread, o servidor falso devolve o callback ao loopback. */
    private val browser: (String) -> Unit = { url -> Thread { Browser.completeLogin(url) }.start() }

    private fun signIn(reauth: AccountRef? = null): ConnectResult = runBlocking {
        adapter.connect(openBrowser = browser, reauth = reauth)
    }

    private fun request(text: String) = AgentRequest(
        requestId = UUID.randomUUID().toString(),
        sessionId = "s-e2e",
        account = AccountRef("codex", "unused"),
        model = "gpt-test-a",
        system = null,
        history = listOf(AgentMessage(AgentRole.User, text)),
        effort = null,
    )

    private fun accountRef(): AccountRef {
        val result = signIn()
        // Só o nome do resultado (enum), nunca token ou URL: a falha do login fica visível no relatório.
        assertTrue("login de teste não conectou: $result", result is ConnectResult.Connected)
        return (result as ConnectResult.Connected).account.ref
    }

    @Test
    fun loginConnectsAndTheVaultFileHoldsNoTokenInClear() {
        val connected = signIn()

        assertTrue(connected is ConnectResult.Connected)
        val account = (connected as ConnectResult.Connected).account
        assertEquals("Dono Teste", account.displayName)
        val bytes = File(dir, "codex-vault.bin").readBytes()
        val text = String(bytes, Charsets.ISO_8859_1)
        assertFalse(fake.issuedAccess.any { text.contains(it) })
        assertFalse(fake.issuedRefresh.any { text.contains(it) })
    }

    @Test
    fun modelsListOnlyVisibleOnes() {
        val ref = accountRef()

        val models = runBlocking { adapter.models(ref) }

        assertEquals(listOf("gpt-test-a", "gpt-test-b"), models.map { it.id })
    }

    @Test
    fun streamedAnswerArrivesAsDeltasAndCompletes() {
        val ref = accountRef()
        fake.responseScript.add(
            FakeOpenAi.sseResponse(
                FakeOpenAi.event("response.created", """{"type":"response.created","response":{"id":"r1"}}"""),
                FakeOpenAi.event("response.output_text.delta", """{"type":"response.output_text.delta","delta":"Oi, "}"""),
                FakeOpenAi.event("response.output_text.delta", """{"type":"response.output_text.delta","delta":"dono."}"""),
                FakeOpenAi.event("response.completed", """{"type":"response.completed","response":{"output":[]}}"""),
            ),
        )

        val events = runBlocking {
            adapter.send(request("oi").copy(account = ref)).toList()
        }

        assertEquals(
            listOf<AgentEvent>(
                AgentEvent.Started,
                AgentEvent.Delta("Oi, "),
                AgentEvent.Delta("dono."),
                AgentEvent.Completed("Oi, dono."),
            ),
            events,
        )
    }

    @Test
    fun cancellingMidStreamStopsTheRequestPromptly() {
        val ref = accountRef()
        // Corpo lento: o primeiro evento chega e o resto fica preso, até o cancelamento.
        fake.responseScript.add(
            FakeOpenAi.sseResponse(
                FakeOpenAi.event("response.created", """{"type":"response.created","response":{"id":"r2"}}"""),
                FakeOpenAi.event("response.output_text.delta", """{"type":"response.output_text.delta","delta":"parcial"}"""),
                FakeOpenAi.event("response.completed", """{"type":"response.completed","response":{"output":[]}}"""),
            ).throttleBody(24, 1, TimeUnit.SECONDS),
        )
        val seen = mutableListOf<AgentEvent>()

        runBlocking {
            val job: Job = launch { adapter.send(request("cancelar").copy(account = ref)).collectInto(seen) }
            withTimeout(30_000) {
                while (seen.none { it is AgentEvent.Delta }) kotlinx.coroutines.delay(50)
            }
            job.cancel()
            withTimeout(10_000) { job.join() }
        }

        assertTrue(seen.none { it is AgentEvent.Completed })
    }

    @Test
    fun reauthenticationReusesTheSameAccount() {
        val first = accountRef()

        val again = signIn(reauth = first) as ConnectResult.Connected

        assertEquals(first, again.account.ref)
        assertEquals(1, runBlocking { vault.accounts() }.size)
    }

    @Test
    fun disconnectRevokesAndForgetsTheAccount() {
        val ref = accountRef()

        val result = runBlocking { adapter.disconnect(ref) }

        assertEquals(DisconnectResult.Disconnected, result)
        assertTrue(runBlocking { vault.accounts() }.isEmpty())
        assertEquals(1, fake.revokeCalls.get())
    }

    private suspend fun <T> kotlinx.coroutines.flow.Flow<T>.collectInto(into: MutableList<T>) {
        collect { into += it }
    }
}
