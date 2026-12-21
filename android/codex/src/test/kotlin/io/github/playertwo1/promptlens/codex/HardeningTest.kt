package io.github.playertwo1.promptlens.codex

import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collect
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.SocketPolicy
import org.junit.After
import org.junit.Before
import org.junit.Test

/** Endurecimento: cancelamento no refresh, corrida no signOut, reautenticação, timeouts. */
class HardeningTest {
    private val clock = FakeClock()
    private lateinit var fake: FakeOpenAi
    private lateinit var vault: MemoryVault
    private val http = OkHttpClient()
    private lateinit var account: CodexAccount
    private lateinit var client: CodexClient

    @Before
    fun setUp() {
        fake = FakeOpenAi(clock)
        vault = MemoryVault()
        account = signIn(null)
        client = CodexClient(fake.endpoints(), vault, http, clock)
    }

    @After
    fun tearDown() {
        fake.close()
    }

    private fun signIn(reauthId: String?): CodexAccount {
        val result = runBlocking {
            CodexLogin(fake.endpoints(), vault, http, clock).signIn(
                { url -> thread { Browser.completeLogin(url) } },
                10_000,
                reauthAccountId = reauthId,
            )
        }
        return assertIs<SignInResult.Success>(result).account
    }

    private fun request() = CodexRequest("gpt-test-a", "Responda em português.", listOf(CodexItem.UserText("PROMPT-SECRET-OLA")))

    private fun expireSoon() {
        clock.now += 3_540_000L
    }

    @Test
    fun cancellingRespondDuringRefreshKeepsSessionUsable() {
        expireSoon()
        fake.refreshBodyDelayMs = 1_500
        runBlocking {
            val job = CoroutineScope(Dispatchers.IO).launch { client.respond(account.id, request()).collect {} }
            waitUntil { fake.refreshCalls.get() >= 1 }
            job.cancelAndJoin()
        }
        fake.refreshBodyDelayMs = 0
        expireSoon()
        val models = runBlocking { client.models(account.id) }
        assertEquals(2, models.size)
        assertEquals(2, fake.refreshCalls.get(), "o refresh rotacionado foi salvo e é o que vale na segunda vez")
    }

    /** Vault com escrita lenta (como um arquivo criptografado): apagar leva 500 ms. */
    private class SlowRemoveVault(private val delegate: MemoryVault) : CodexVault by delegate {
        override suspend fun remove(accountId: String) {
            delay(500)
            delegate.remove(accountId)
        }

        override suspend fun clearTokens(accountId: String) {
            delay(500)
            delegate.clearTokens(accountId)
        }
    }

    @Test
    fun signOutWithNetworkDownAndQueuedRefreshLeavesNoTokens() {
        expireSoon()
        fake.revokeSocketPolicy = SocketPolicy.DISCONNECT_AFTER_REQUEST
        fake.refreshBodyDelayMs = 1_000
        val slowClient = CodexClient(fake.endpoints(), SlowRemoveVault(vault), http, clock)
        runBlocking {
            coroutineScope {
                val signOut = async(Dispatchers.IO) { slowClient.signOut(account.id) }
                delay(100)
                val respond = async(Dispatchers.IO) { runCatching { slowClient.respond(account.id, request()).toList() } }
                signOut.await()
                respond.await()
            }
        }
        assertNull(vault.tokensOf(account.id), "um refresh na fila não pode ressuscitar a sessão")
    }

    @Test
    fun signOutCancelledDuringRevocationStillClearsTokens() {
        fake.revokeSocketPolicy = SocketPolicy.DISCONNECT_AFTER_REQUEST
        runBlocking {
            val job = launch(Dispatchers.IO) { client.signOut(account.id) }
            waitUntil { fake.revokeCalls.get() >= 1 }
            job.cancelAndJoin()
        }
        assertNull(vault.tokensOf(account.id))
    }

    @Test
    fun signOutKeepsAccountSoReauthenticationStillWorks() {
        runBlocking { client.signOut(account.id) }
        assertEquals(listOf(account.id), runBlocking { vault.accounts() }.map { it.id })
        assertFalse(runBlocking { client.isSignedIn(account.id) })
        val again = signIn(account.id)
        assertEquals(account.clientId, again.clientId, "reautenticação reusa o client_id salvo")
        assertTrue(runBlocking { client.isSignedIn(account.id) })
    }

    @Test
    fun terminalRefreshClearsTokensButKeepsAccountForReauth() {
        expireSoon()
        fake.refreshError = "invalid_grant"
        val error = assertFailsWith<CodexException> { runBlocking { client.models(account.id) } }
        assertEquals(CodexError.ReauthRequired, error.error)
        assertNull(vault.tokensOf(account.id))
        assertEquals(listOf(account.id), runBlocking { vault.accounts() }.map { it.id })
        assertFalse(runBlocking { client.isSignedIn(account.id) })

        fake.refreshError = null
        val again = signIn(account.id)
        assertEquals(account.clientId, again.clientId)
    }

    @Test
    fun forgetRemovesTokensAndAccount() {
        runBlocking { client.forget(account.id) }
        assertTrue(runBlocking { vault.accounts() }.isEmpty())
        assertNull(vault.tokensOf(account.id))
    }

    @Test
    fun forgetCallsRemoveOnceWithoutClearTokens() {
        var clearCalls = 0
        var removeCalls = 0
        val countingVault = object : CodexVault by vault {
            override suspend fun clearTokens(accountId: String) {
                clearCalls++
                vault.clearTokens(accountId)
            }

            override suspend fun remove(accountId: String) {
                removeCalls++
                vault.remove(accountId)
            }
        }
        val countingClient = CodexClient(fake.endpoints(), countingVault, http, clock)

        val result = runBlocking { countingClient.forget(account.id) }

        assertEquals(SignOutResult.Revoked, result)
        assertEquals(0, clearCalls, "forget não deve gravar clearTokens antes de remove")
        assertEquals(1, removeCalls, "forget deve remover a conta em uma única escrita")
        assertTrue(runBlocking { vault.accounts() }.isEmpty())
        assertNull(vault.tokensOf(account.id))
    }

    @Test
    fun forgetCancelledDuringRevocationStillRemovesAccountOnce() {
        var clearCalls = 0
        var removeCalls = 0
        val countingVault = object : CodexVault by vault {
            override suspend fun clearTokens(accountId: String) {
                clearCalls++
                vault.clearTokens(accountId)
            }

            override suspend fun remove(accountId: String) {
                removeCalls++
                vault.remove(accountId)
            }
        }
        val countingClient = CodexClient(fake.endpoints(), countingVault, http, clock)
        fake.revokeSocketPolicy = SocketPolicy.DISCONNECT_AFTER_REQUEST

        runBlocking {
            val job = launch(Dispatchers.IO) { countingClient.forget(account.id) }
            waitUntil { fake.revokeCalls.get() >= 1 }
            job.cancelAndJoin()
        }

        assertEquals(0, clearCalls)
        assertEquals(1, removeCalls)
        assertTrue(runBlocking { vault.accounts() }.isEmpty())
        assertNull(vault.tokensOf(account.id))
    }

    @Test
    fun reauthWithDifferentIdentityFailsWithoutWriting() {
        val before = vault.tokensOf(account.id)!!.access
        fake.subject = "outra-pessoa"
        val result = runBlocking {
            CodexLogin(fake.endpoints(), vault, http, clock).signIn(
                { url -> thread { Browser.completeLogin(url) } },
                10_000,
                reauthAccountId = account.id,
            )
        }
        val failed = assertIs<SignInResult.Failed>(result)
        assertIs<CodexError.Protocol>(failed.reason)
        assertEquals(before, vault.tokensOf(account.id)!!.access, "nada pode ser gravado")
        assertEquals(1, runBlocking { vault.accounts() }.size)
    }

    @Test
    fun transportUsesStreamingTimeoutsRegardlessOfCallerClient() {
        val strict = OkHttpClient.Builder().readTimeout(1, TimeUnit.SECONDS).callTimeout(2, TimeUnit.SECONDS).build()
        val transport = CodexTransport(fake.endpoints(), strict)
        assertEquals(0, transport.streamClient.callTimeoutMillis)
        assertEquals(5 * 60_000, transport.streamClient.readTimeoutMillis)
        assertEquals(30_000, transport.streamClient.connectTimeoutMillis)
        assertEquals(30_000, transport.streamClient.writeTimeoutMillis)
        assertEquals(30_000, transport.shortClient.callTimeoutMillis)
    }

    @Test
    fun longPauseInStreamingDoesNotTimeOutWithCallerReadTimeoutOfOneSecond() {
        val strict = OkHttpClient.Builder().readTimeout(1, TimeUnit.SECONDS).build()
        val streaming = CodexClient(fake.endpoints(), vault, strict, clock)
        fake.responseScript.add(
            FakeOpenAi.sseResponse(
                FakeOpenAi.event("response.output_text.delta", """{"type":"response.output_text.delta","delta":"ok"}"""),
                FakeOpenAi.event("response.completed", """{"type":"response.completed","response":{}}"""),
            ).setBodyDelay(2_500, TimeUnit.MILLISECONDS),
        )
        val events = runBlocking { withTimeout(15_000) { streaming.respond(account.id, request()).toList() } }
        assertIs<CodexEvent.Completed>(events.last())
    }
}
