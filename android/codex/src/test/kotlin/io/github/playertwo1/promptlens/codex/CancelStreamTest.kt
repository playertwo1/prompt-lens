package io.github.playertwo1.promptlens.codex

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.MockResponse
import org.junit.Test
import java.io.IOException
import java.io.InputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/**
 * Prova do cancelamento no servidor: um servidor TCP cru escreve o stream devagar e registra quando a
 * escrita falha. Cancelar o Flow no meio do stream deve fechar a conexão do lado do servidor.
 */
class CancelStreamTest {
    private fun readHeaders(input: InputStream) {
        val window = StringBuilder()
        while (!window.endsWith("\r\n\r\n")) {
            val b = input.read()
            if (b < 0) return
            window.append(b.toChar())
        }
    }

    @Test
    fun cancellingFlowMidStreamClosesTheServerConnection() {
        val clock = FakeClock()
        val fake = FakeOpenAi(clock)
        val server = ServerSocket(0, 4, InetAddress.getByName("127.0.0.1"))
        val serverWriteFailed = CountDownLatch(1)
        try {
            thread(isDaemon = true) {
                try {
                    server.accept().use { socket ->
                        readHeaders(socket.getInputStream())
                        val out = socket.getOutputStream()
                        out.write(
                            (
                                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n" +
                                    "Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
                                ).toByteArray(),
                        )
                        out.flush()
                        val event = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"x\"}\n\n"
                        val chunk = "${Integer.toHexString(event.length)}\r\n$event\r\n".toByteArray()
                        while (true) {
                            out.write(chunk)
                            out.flush()
                            Thread.sleep(20)
                        }
                    }
                } catch (e: IOException) {
                    serverWriteFailed.countDown()
                } catch (e: java.net.SocketException) {
                    serverWriteFailed.countDown()
                }
            }

            val base = fake.endpoints()
            val endpoints = base.copy(apiBase = "http://127.0.0.1:${server.localPort}/v1")
            val vault = MemoryVault()
            val login = runBlocking {
                CodexLogin(base, vault, OkHttpClient(), clock).signIn({ url -> thread { Browser.completeLogin(url) } }, 10_000)
            }
            val account = (login as SignInResult.Success).account
            val client = CodexClient(endpoints, vault, OkHttpClient(), clock)

            val first = runBlocking {
                withTimeout(10_000) {
                    client.respond(account.id, CodexRequest("m", "i", listOf(CodexItem.UserText("oi")))).first()
                }
            }
            assertIs<CodexEvent.TextDelta>(first)

            assertTrue(
                serverWriteFailed.await(5, TimeUnit.SECONDS),
                "cancelar o Flow deve fechar a conexão: a escrita do servidor precisa falhar",
            )
        } finally {
            server.close()
            fake.close()
        }
    }

    @Test
    fun cancellingRespondDuring401RefreshDoesNotSendRetryRequest() {
        val clock = FakeClock()
        val fake = FakeOpenAi(clock)
        try {
            val vault = MemoryVault()
            val http = OkHttpClient()
            val login = runBlocking {
                CodexLogin(fake.endpoints(), vault, http, clock)
                    .signIn({ url -> thread { Browser.completeLogin(url) } }, 10_000)
            }
            val account = assertIs<SignInResult.Success>(login).account
            val client = CodexClient(fake.endpoints(), vault, http, clock)

            fake.responseScript.add(MockResponse().setResponseCode(401))
            fake.responseScript.add(
                MockResponse()
                    .setResponseCode(200)
                    .addHeader("Content-Type", "text/event-stream")
                    .setBody(
                        FakeOpenAi.event(
                            "response.completed",
                            """{"type":"response.completed","response":{"id":"resp_retry"}}""",
                        ),
                    ),
            )
            fake.refreshBodyDelayMs = 1_000

            runBlocking {
                withTimeout(10_000) {
                    val job = CoroutineScope(Dispatchers.IO).launch {
                        client.respond(
                            account.id,
                            CodexRequest("gpt-test-a", "i", listOf(CodexItem.UserText("oi"))),
                        ).collect {}
                    }
                    waitUntil { fake.refreshCalls.get() >= 1 }
                    job.cancelAndJoin()
                }
            }

            assertEquals(1, fake.refreshCalls.get(), "o refresh após 401 deve executar uma vez")
            assertEquals(
                1,
                fake.requests.count { it.path == "/v1/responses" },
                "cancelar durante o refresh do 401 não pode disparar uma segunda chamada a /responses",
            )
            assertEquals(
                fake.issuedRefresh.last(),
                vault.tokensOf(account.id)?.refresh,
                "o refresh rotacionado continua salvo no cofre mesmo após cancelamento",
            )
        } finally {
            fake.close()
        }
    }
}
