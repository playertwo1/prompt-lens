package io.github.playertwo1.promptlens.agent

import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import okhttp3.Call
import okhttp3.MediaType
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.RequestBody
import okio.BufferedSink
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Shared OkHttp client configuration for API-key adapters (Anthropic, Gemini).
 * Disables redirects (so API keys never leak to another host) and automatic retries.
 */
internal class ApiHttpClients(base: OkHttpClient = OkHttpClient()) {
    val streamClient: OkHttpClient = base.newBuilder()
        .followRedirects(false)
        .followSslRedirects(false)
        .retryOnConnectionFailure(false)
        .connectTimeout(30, TimeUnit.SECONDS)
        .writeTimeout(30, TimeUnit.SECONDS)
        .readTimeout(5, TimeUnit.MINUTES)
        .callTimeout(0, TimeUnit.SECONDS)
        .build()

    val shortClient: OkHttpClient = streamClient.newBuilder()
        .readTimeout(30, TimeUnit.SECONDS)
        .callTimeout(30, TimeUnit.SECONDS)
        .build()
}

/** Cancels the HTTP [call] when the surrounding coroutine is cancelled, even mid-read. */
internal suspend fun <T> cancellingWith(call: Call, block: suspend () -> T): T = coroutineScope {
    val done = AtomicBoolean(false)
    val watcher = launch(Dispatchers.IO, start = CoroutineStart.ATOMIC) {
        try {
            awaitCancellation()
        } finally {
            if (!done.get()) call.cancel()
        }
    }
    try {
        block().also { done.set(true) }
    } finally {
        watcher.cancel()
    }
}

/** One-shot JSON request body: OkHttp will not retry it automatically, and [started] tracks write start. */
internal class OnceBody(
    private val bytes: ByteArray,
    private val mediaType: MediaType = JSON_MEDIA_TYPE,
) : RequestBody() {
    @Volatile
    var started = false
        private set

    override fun contentType(): MediaType = mediaType

    override fun contentLength(): Long = bytes.size.toLong()

    override fun isOneShot(): Boolean = true

    override fun writeTo(sink: BufferedSink) {
        started = true
        sink.write(bytes)
    }

    companion object {
        internal val JSON_MEDIA_TYPE: MediaType = "application/json; charset=utf-8".toMediaType()
    }
}
