package io.github.playertwo1.promptlens.codex

import kotlin.concurrent.thread
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.flow.toList
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.SocketPolicy
import org.junit.Test

/**
 * Varre todas as mensagens, exceções, toString e stack traces produzidos pelos fluxos de falha
 * e confirma que nenhum token falso, código, verifier ou prompt aparece.
 */
class LeakTest {
    @Test
    fun noSecretAppearsInAnyResultExceptionOrToString() {
        val clock = FakeClock()
        val fake = FakeOpenAi(clock)
        try {
            val vault = MemoryVault()
            val http = OkHttpClient()
            val endpoints = fake.endpoints()
            val sink = StringBuilder()
            fun collect(vararg values: Any?) {
                values.forEach { v ->
                    sink.append(v.toString()).append('\n')
                    if (v is Throwable) sink.append(v.stackTraceToString()).append('\n')
                }
            }
            val prompt = "PROMPT-SECRET-OLA"

            fake.tamper = FakeOpenAi.Tamper.NONCE
            val rejected = runBlocking {
                CodexLogin(endpoints, vault, http, clock).signIn({ url -> thread { Browser.completeLogin(url) } }, 10_000)
            }
            collect(rejected)

            fake.tamper = FakeOpenAi.Tamper.NONE
            val result = runBlocking {
                CodexLogin(endpoints, vault, http, clock).signIn({ url -> thread { Browser.completeLogin(url) } }, 10_000)
            }
            val account = (result as SignInResult.Success).account
            collect(result, vault.tokensOf(account.id), account, CodexRequest("m", "i", listOf(CodexItem.UserText(prompt))))
            val client = CodexClient(endpoints, vault, http, clock)

            clock.now += 3_540_000L
            fake.refreshError = "invalid_grant"
            collect(runCatching { runBlocking { client.models(account.id) } }.exceptionOrNull())
            fake.refreshError = null

            val reloaded = runBlocking {
                CodexLogin(endpoints, vault, http, clock).signIn({ url -> thread { Browser.completeLogin(url) } }, 10_000)
            }
            val fresh = (reloaded as SignInResult.Success).account
            fake.responseScript.add(MockResponse().setResponseCode(401))
            fake.responseScript.add(MockResponse().setResponseCode(401))
            collect(runBlocking { client.respond(fresh.id, CodexRequest("m", "i", listOf(CodexItem.UserText(prompt)))).toList() })

            fake.responseScript.add(FakeOpenAi.sseResponse(FakeOpenAi.event("response.created", """{"response":{"id":"r"}}""")).setSocketPolicy(SocketPolicy.DISCONNECT_DURING_RESPONSE_BODY))
            collect(runBlocking { client.respond(fresh.id, CodexRequest("m", "i", listOf(CodexItem.UserText(prompt)))).toList() })

            fake.revokeSocketPolicy = SocketPolicy.DISCONNECT_AFTER_REQUEST
            collect(runBlocking { client.signOut(fresh.id) })

            val secrets = fake.issuedAccess + fake.issuedRefresh + fake.issuedIdTokens +
                listOfNotNull(fake.lastCode, fake.lastVerifier) + listOf(prompt, "AT-SECRET", "RT-SECRET", "eyJ")
            val text = sink.toString()
            for (secret in secrets) {
                assertFalse(text.contains(secret), "vazamento em mensagem ou toString: prefixo ${secret.take(12)}")
            }
            assertTrue(text.contains("CodexTokens(redacted)"), "a varredura deve cobrir CodexTokens.toString")
            assertTrue(text.contains("CodexRequest(model=m"), "a varredura deve cobrir CodexRequest.toString")
        } finally {
            fake.close()
        }
    }

    @Test
    fun codexRequestAndItemsRedactPrompts() {
        val request = CodexRequest("m", "instr", listOf(CodexItem.UserText("SEGREDO-DO-PROMPT")))
        assertFalse(request.toString().contains("SEGREDO-DO-PROMPT"))
        assertFalse(CodexItem.FunctionCall("c", "n", "{\"k\":\"SEGREDO\"}").toString().contains("SEGREDO"))
        assertFalse(CodexItem.FunctionCallOutput("c", "SEGREDO").toString().contains("SEGREDO"))
        assertFalse(CodexTokens("AT-X", "RT-X", null, 0).toString().contains("AT-X"))
        assertTrue(request.toString().startsWith("CodexRequest("))
    }
}
