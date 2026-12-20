package io.github.playertwo1.promptlens.codex

import java.net.ConnectException
import java.net.InetSocketAddress
import java.net.Socket
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.concurrent.thread
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import org.junit.After
import org.junit.Before
import org.junit.Test

class LoginTest {
    private val clock = FakeClock()
    private lateinit var fake: FakeOpenAi
    private lateinit var vault: MemoryVault
    private val http = OkHttpClient()

    @Before
    fun setUp() {
        fake = FakeOpenAi(clock)
        vault = MemoryVault()
    }

    @After
    fun tearDown() {
        fake.close()
    }

    private fun login(timeoutMs: Long = 10_000, openBrowser: (String) -> Unit = ::browserCompletes): SignInResult =
        runBlocking { CodexLogin(fake.endpoints(), vault, http, clock).signIn(openBrowser, timeoutMs) }

    private fun browserCompletes(url: String) {
        thread { Browser.completeLogin(url) }
    }

    @Test
    fun happyPathUsesIssuedClientIdAndPkceAndSavesAccount() {
        val result = login()

        val account = assertIs<SignInResult.Success>(result).account
        assertEquals(fake.issuedClientId, account.clientId)
        assertEquals("dono@example.test", account.email)
        assertEquals("Dono Teste", account.displayName)
        assertNotNull(vault.tokensOf(account.id), "tokens devem estar salvos")

        val authorize = assertNotNull(fake.lastAuthorizeUrl).toHttpUrl()
        assertEquals(CodexContract.DYNAMIC_CLIENT_ID, authorize.queryParameter("client_id"))
        assertEquals(CodexContract.SCOPES, authorize.queryParameter("scope"))
        assertEquals(fake.endpoints().apiBase, authorize.queryParameter("resource"))
        assertEquals("S256", authorize.queryParameter("code_challenge_method"))
        assertEquals("code", authorize.queryParameter("response_type"))
        assertEquals("PromptLens", authorize.queryParameter("agent_name_hint"))
        assertTrue(assertNotNull(authorize.queryParameter("ext_agent_host_id")).startsWith("urn:uuid:"))
        assertEquals(43, assertNotNull(authorize.queryParameter("state")).length)
        assertEquals(43, assertNotNull(authorize.queryParameter("nonce")).length)
        val redirect = assertNotNull(authorize.queryParameter("redirect_uri"))
        assertTrue(redirect.startsWith("http://127.0.0.1:") && redirect.endsWith("/auth/callback"), redirect)

        // O servidor só troca o código se client_id, redirect, resource e PKCE baterem; aqui conferimos o corpo.
        val exchange = fake.requests.single { it.path == "/api/accounts/oauth/token" && it.body.contains("authorization_code") }
        assertTrue(exchange.body.contains("client_id=oaiapp_test_client_1"), "troca deve usar o client_id emitido")
        assertEquals(1, fake.exchangeCalls.get())
    }

    @Test
    fun wrongStateIsRejectedAndLoginStillSucceedsWithRightState() {
        val statuses = CopyOnWriteArrayList<Int>()
        val result = login { url ->
            thread {
                val location = assertNotNull(Browser.location(url))
                statuses.add(Browser.visitRaw(Browser.withState(location, "estado-errado")))
                statuses.add(Browser.visitRaw(location))
            }
        }
        assertIs<SignInResult.Success>(result)
        assertEquals(listOf(400, 200), statuses.toList())
    }

    @Test
    fun duplicateCallbackDoesNotProduceSecondExchange() {
        val statuses = CopyOnWriteArrayList<Int>()
        val result = login { url ->
            thread {
                val location = assertNotNull(Browser.location(url))
                val a = thread { statuses.add(Browser.visitRaw(location)) }
                val b = thread { statuses.add(Browser.visitRaw(location)) }
                a.join()
                b.join()
            }
        }
        assertIs<SignInResult.Success>(result)
        assertEquals(1, fake.exchangeCalls.get(), "um único código, uma única troca")
        assertTrue(statuses.count { it == 200 } == 1, "exatamente um callback aceito: $statuses")
    }

    @Test
    fun accessDeniedMapsToCancelled() {
        fake.authorizeDenied = true
        assertEquals(SignInResult.Cancelled, login())
        assertEquals(0, fake.tokenCalls.get())
    }

    @Test
    fun noCallbackMapsToTimedOut() {
        assertEquals(SignInResult.TimedOut, login(timeoutMs = 600) {})
    }

    @Test
    fun cancellationClosesLoopbackPort() {
        runBlocking {
            val opened = CompletableDeferred<String>()
            val job = launch(Dispatchers.IO) {
                CodexLogin(fake.endpoints(), vault, http, clock).signIn({ opened.complete(it) }, 60_000)
            }
            val url = withTimeout(5_000) { opened.await() }
            val port = assertNotNull(url.toHttpUrl().queryParameter("redirect_uri")).toHttpUrl().port
            job.cancelAndJoin()
            assertTrue(isRefused(port), "porta $port deve estar fechada após cancelamento")
        }
    }

    @Test
    fun invalidIdTokensAreRejected() {
        val cases = listOf(
            FakeOpenAi.Tamper.NONCE,
            FakeOpenAi.Tamper.AUD,
            FakeOpenAi.Tamper.SIGNATURE,
            FakeOpenAi.Tamper.ALG_NONE,
            FakeOpenAi.Tamper.ALG_HS256,
            FakeOpenAi.Tamper.EXPIRED,
            FakeOpenAi.Tamper.ISS,
        )
        for (tamper in cases) {
            fake.tamper = tamper
            val result = login()
            val failed = assertIs<SignInResult.Failed>(result, "tamper=$tamper")
            assertIs<CodexError.Protocol>(failed.reason, "tamper=$tamper")
        }
        assertTrue(vault.accountMap.isEmpty(), "nada deve ser salvo com id_token inválido")
    }

    @Test
    fun missingIssuedClientIdIsIncompleteRegistration() {
        fake.omitClientIdInCallback = true
        val failed = assertIs<SignInResult.Failed>(login())
        assertIs<CodexError.Protocol>(failed.reason)
        assertEquals(0, fake.exchangeCalls.get())
    }

    @Test
    fun reauthReusesSavedClientIdWithoutRegistering() {
        val first = assertIs<SignInResult.Success>(login()).account
        val result = runBlocking {
            CodexLogin(fake.endpoints(), vault, http, clock).signIn(::browserCompletes, 10_000, reauthAccountId = first.id)
        }
        assertIs<SignInResult.Success>(result)
        val authorize = assertNotNull(fake.lastAuthorizeUrl).toHttpUrl()
        assertEquals(fake.issuedClientId, authorize.queryParameter("client_id"))
        assertEquals(null, authorize.queryParameter("agent_name_hint"))
        assertEquals("dono@example.test", authorize.queryParameter("login_hint"))
    }

    @Test
    fun invalidHostIdFailsBeforeAnyRequest() {
        val badVault = object : CodexVault by vault {
            override suspend fun hostId(): String = "dono@example.test"
        }
        val result = runBlocking {
            CodexLogin(fake.endpoints(), badVault, http, clock).signIn(::browserCompletes, 5_000)
        }
        assertIs<SignInResult.Failed>(result)
        assertEquals(0, fake.tokenCalls.get())
    }

    private fun isRefused(port: Int): Boolean {
        repeat(20) {
            try {
                Socket().use { it.connect(InetSocketAddress("127.0.0.1", port), 300) }
            } catch (e: ConnectException) {
                return true
            }
            Thread.sleep(50)
        }
        return false
    }
}
