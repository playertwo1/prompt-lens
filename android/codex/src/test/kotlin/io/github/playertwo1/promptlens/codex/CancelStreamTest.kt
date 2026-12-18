package io.github.playertwo1.promptlens.codex

import java.io.IOException
import java.io.InputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import okhttp3.OkHttpClient
import org.junit.Test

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
                            ("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n" +
                                "Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n").toByteArray(),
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
}
