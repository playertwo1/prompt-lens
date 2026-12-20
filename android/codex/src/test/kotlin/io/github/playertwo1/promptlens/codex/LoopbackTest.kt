package io.github.playertwo1.promptlens.codex

import java.net.HttpURLConnection
import java.net.Socket
import java.net.URL
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.junit.Test

class LoopbackTest {
    private fun get(port: Int, path: String, acceptLanguage: String? = null): Pair<Int, HttpURLConnection> {
        val conn = URL("http://127.0.0.1:$port$path").openConnection() as HttpURLConnection
        conn.instanceFollowRedirects = false
        conn.connectTimeout = 5_000
        conn.readTimeout = 5_000
        acceptLanguage?.let { conn.setRequestProperty("Accept-Language", it) }
        return conn.responseCode to conn
    }

    @Test
    fun wrongPathsAndFaviconGet4xxAndWaitContinues() {
        val listener = LoopbackListener("estado-1")
        runBlocking {
            val waiting = async(Dispatchers.IO) { listener.await(10_000) }
            assertEquals(404, withContext(Dispatchers.IO) { get(listener.port, "/favicon.ico").first })
            assertEquals(404, withContext(Dispatchers.IO) { get(listener.port, "/callback?state=estado-1&code=x").first })
            assertEquals(
                200,
                withContext(Dispatchers.IO) { get(listener.port, "/auth/callback?code=abc&state=estado-1").first },
            )
            assertEquals(CallbackResult.Authorized("abc", null, null), waiting.await())
        }
    }

    @Test
    fun wrongStateIsRejectedAndNeverAccepted() {
        val listener = LoopbackListener("estado-certo")
        runBlocking {
            val waiting = async(Dispatchers.IO) { listener.await(10_000) }
            assertEquals(400, withContext(Dispatchers.IO) { get(listener.port, "/auth/callback?code=x&state=errado").first })
            assertEquals(400, withContext(Dispatchers.IO) { get(listener.port, "/auth/callback?code=x").first })
            withContext(Dispatchers.IO) { get(listener.port, "/auth/callback?code=ok&state=estado-certo") }
            assertEquals(CallbackResult.Authorized("ok", null, null), waiting.await())
        }
    }

    @Test
    fun nonGetMethodIsRejected() {
        val listener = LoopbackListener("s")
        runBlocking {
            val waiting = async(Dispatchers.IO) { listener.await(10_000) }
            val status = withContext(Dispatchers.IO) {
                Socket("127.0.0.1", listener.port).use { socket ->
                    socket.getOutputStream().write("POST /auth/callback HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n".toByteArray())
                    socket.getInputStream().bufferedReader().readLine()
                }
            }
            assertTrue(status.startsWith("HTTP/1.1 405"), status)
            withContext(Dispatchers.IO) { get(listener.port, "/auth/callback?code=ok&state=s") }
            waiting.await()
        }
    }

    @Test
    fun slowClientDoesNotBlockTheRealCallback() {
        val listener = LoopbackListener("s-lento")
        runBlocking {
            val waiting = async(Dispatchers.IO) { listener.await(10_000) }
            val slow = Socket("127.0.0.1", listener.port)
            val started = System.nanoTime()
            withContext(Dispatchers.IO) { get(listener.port, "/auth/callback?code=ok&state=s-lento") }
            assertEquals(CallbackResult.Authorized("ok", null, null), waiting.await())
            assertTrue((System.nanoTime() - started) / 1_000_000 < 2_500, "cliente lento não pode atrasar o callback")
            slow.close()
        }
    }

    @Test
    fun oversizedRequestLineIsDroppedAndWaitContinues() {
        val listener = LoopbackListener("s-grande")
        runBlocking {
            val waiting = async(Dispatchers.IO) { listener.await(10_000) }
            withContext(Dispatchers.IO) {
                Socket("127.0.0.1", listener.port).use { socket ->
                    socket.getOutputStream().write(("GET /" + "a".repeat(5_000) + " HTTP/1.1\r\n\r\n").toByteArray())
                    socket.getInputStream().readBytes()
                }
            }
            withContext(Dispatchers.IO) { get(listener.port, "/auth/callback?code=ok&state=s-grande") }
            assertIs<CallbackResult.Authorized>(waiting.await())
        }
    }

    @Test
    fun successPageHasSecurityHeadersAndNoReflection() {
        val listener = LoopbackListener("estado-p")
        runBlocking {
            val waiting = async(Dispatchers.IO) { listener.await(10_000) }
            val (status, conn) = withContext(Dispatchers.IO) {
                get(listener.port, "/auth/callback?code=CODIGO-NAO-REFLETIR&state=estado-p", acceptLanguage = "pt-BR,pt;q=0.9")
            }
            val body = withContext(Dispatchers.IO) { conn.inputStream.bufferedReader().readText() }
            assertEquals(200, status)
            assertEquals("no-store", conn.getHeaderField("Cache-Control"))
            assertEquals("no-referrer", conn.getHeaderField("Referrer-Policy"))
            assertTrue(body.contains("lang=\"pt-BR\""))
            assertTrue(body.contains("Autorização recebida"), "a página deve dizer que a autorização foi recebida")
            assertFalse(body.contains("Conta conectada"), "a troca ainda não ocorreu quando a página aparece")
            assertTrue(!body.contains("CODIGO-NAO-REFLETIR") && !body.contains("estado-p"), "página não reflete parâmetros")
            waiting.await()
        }
    }

    @Test
    fun englishPageForOtherLanguages() {
        val listener = LoopbackListener("e")
        runBlocking {
            val waiting = async(Dispatchers.IO) { listener.await(10_000) }
            val conn = withContext(Dispatchers.IO) {
                get(listener.port, "/auth/callback?code=c&state=e", acceptLanguage = "fr").second
            }
            val body = withContext(Dispatchers.IO) { conn.inputStream.bufferedReader().readText() }
            assertTrue(body.contains("lang=\"en\""))
            waiting.await()
        }
    }

    @Test
    fun accessDeniedWithRightStateIsDenied() {
        val listener = LoopbackListener("neg")
        runBlocking {
            val waiting = async(Dispatchers.IO) { listener.await(10_000) }
            withContext(Dispatchers.IO) { get(listener.port, "/auth/callback?error=access_denied&state=neg") }
            assertEquals(CallbackResult.Denied, waiting.await())
        }
    }

    @Test
    fun noCallbackReturnsNullAtTimeout() {
        val listener = LoopbackListener("t")
        assertNull(runBlocking { listener.await(300) })
    }
}
