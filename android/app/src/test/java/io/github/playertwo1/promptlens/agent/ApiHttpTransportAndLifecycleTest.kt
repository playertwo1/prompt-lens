package io.github.playertwo1.promptlens.agent

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import okhttp3.Call
import okhttp3.Callback
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okio.Buffer
import okio.Timeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException
import java.util.concurrent.atomic.AtomicBoolean

class ApiHttpTransportAndLifecycleTest {
    @Test
    fun apiHttpClientsDisablesRedirectsAndRetriesWithExpectedTimeouts() {
        val clients = ApiHttpClients(OkHttpClient())

        assertFalse(clients.streamClient.followRedirects)
        assertFalse(clients.streamClient.followSslRedirects)
        assertFalse(clients.streamClient.retryOnConnectionFailure)
        assertEquals(30_000, clients.streamClient.connectTimeoutMillis)
        assertEquals(30_000, clients.streamClient.writeTimeoutMillis)
        assertEquals(300_000, clients.streamClient.readTimeoutMillis)
        assertEquals(0, clients.streamClient.callTimeoutMillis)

        assertFalse(clients.shortClient.followRedirects)
        assertFalse(clients.shortClient.followSslRedirects)
        assertFalse(clients.shortClient.retryOnConnectionFailure)
        assertEquals(30_000, clients.shortClient.readTimeoutMillis)
        assertEquals(30_000, clients.shortClient.callTimeoutMillis)
    }

    @Test
    fun onceBodyReportsOneShotAndTracksWriteStart() {
        val payload = "{\"ok\":true}".toByteArray(Charsets.UTF_8)
        val body = OnceBody(payload)

        assertTrue(body.isOneShot())
        assertEquals(payload.size.toLong(), body.contentLength())
        assertFalse(body.started)

        val sink = Buffer()
        body.writeTo(sink)

        assertTrue(body.started)
        assertEquals("{\"ok\":true}", sink.readUtf8())
    }

    @Test
    fun cancellingWithCancelsCallWhenCoroutineIsCancelled() = runBlocking {
        val fakeCall = FakeCall()
        val entered = CompletableDeferred<Unit>()
        val job = launch {
            cancellingWith(fakeCall) {
                entered.complete(Unit)
                CompletableDeferred<Unit>().await()
            }
        }
        entered.await()
        job.cancel()
        job.join()

        assertTrue(fakeCall.canceled.get())
    }

    @Test
    fun computeAccountIdHonorsProviderByteLengths() {
        val salt = "test-salt".toByteArray(Charsets.UTF_8)
        val secret = "sk-test-secret-key-1234567890"

        val anthropicId = ApiKeyCatalogLifecycle.computeAccountId(salt, secret, byteCount = 16)
        val geminiId = ApiKeyCatalogLifecycle.computeAccountId(salt, secret, byteCount = 12)

        assertEquals(32, anthropicId.length)
        assertEquals(24, geminiId.length)
        assertTrue(anthropicId.startsWith(geminiId))
        assertNotEquals(
            anthropicId,
            ApiKeyCatalogLifecycle.computeAccountId(salt, "$secret-other", byteCount = 16),
        )
    }

    private class FakeCall : Call {
        val canceled = AtomicBoolean(false)

        override fun request(): Request = Request.Builder().url("https://example.test").build()

        override fun execute(): Response = throw IOException("not used")

        override fun enqueue(responseCallback: Callback) = Unit

        override fun cancel() {
            canceled.set(true)
        }

        override fun isExecuted(): Boolean = false

        override fun isCanceled(): Boolean = canceled.get()

        override fun timeout(): Timeout = Timeout.NONE

        override fun clone(): Call = FakeCall()
    }
}
