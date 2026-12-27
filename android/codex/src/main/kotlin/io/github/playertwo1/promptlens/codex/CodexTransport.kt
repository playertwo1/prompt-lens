package io.github.playertwo1.promptlens.codex

import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import okhttp3.Call
import okhttp3.FormBody
import okhttp3.OkHttpClient
import okhttp3.Request
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Executa [block] (bloqueante, em IO) e cancela [call] se a corrotina for cancelada.
 * Usa API pública: um observador que aguarda o cancelamento e então cancela a chamada OkHttp.
 */
internal suspend fun <T> cancelCallOnCancel(onCancel: () -> Unit, block: suspend () -> T): T = coroutineScope {
    val completed = AtomicBoolean(false)
    val watcher = launch(start = CoroutineStart.UNDISPATCHED) {
        try {
            awaitCancellation()
        } finally {
            if (!completed.get()) onCancel()
        }
    }
    try {
        block()
    } finally {
        completed.set(true)
        watcher.cancel()
    }
}

/** Resposta já lida e fechada; o corpo tem limite de tamanho. */
internal class Reply(val code: Int, val retryAfter: String?, val body: ByteArray) {
    fun json(): JsonObject = parseJsonObject(body.toString(Charsets.UTF_8))
}

/** Resultado de uma chamada ao endpoint de token. Nunca carrega texto de erro do servidor. */
internal sealed interface TokenCall {
    data class Ok(val json: JsonObject) : TokenCall
    data class Rejected(val status: Int, val code: String?) : TokenCall
    data class ServerError(val status: Int) : TokenCall
}

/**
 * Cliente HTTP estrito: redirects desativados, HTTPS obrigatório (exceto endpoints de teste),
 * corpos com limite de tamanho e cancelamento que fecha a chamada OkHttp.
 */
internal class CodexTransport(val endpoints: CodexEndpoints, http: OkHttpClient) {
    /**
     * Chamadas curtas (token, revogação, modelos, JWKS): callTimeout finito de 30 s.
     * Os timeouts do OkHttpClient recebido são substituídos; o cliente do chamador não define o comportamento.
     */
    internal val shortClient: OkHttpClient = http.newBuilder()
        .followRedirects(false)
        .followSslRedirects(false)
        .retryOnConnectionFailure(false)
        .connectTimeout(30, TimeUnit.SECONDS)
        .writeTimeout(30, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .callTimeout(30, TimeUnit.SECONDS)
        .build()

    /**
     * Streaming do Responses: raciocínio longo pode pausar o corpo por minutos. readTimeout de 5 min,
     * sem callTimeout. retryOnConnectionFailure desligado: o OkHttp não reenvia um POST de resultado desconhecido.
     */
    internal val streamClient: OkHttpClient = http.newBuilder()
        .followRedirects(false)
        .followSslRedirects(false)
        .retryOnConnectionFailure(false)
        .connectTimeout(30, TimeUnit.SECONDS)
        .writeTimeout(30, TimeUnit.SECONDS)
        .readTimeout(5, TimeUnit.MINUTES)
        .callTimeout(0, TimeUnit.SECONDS)
        .build()

    /** Cliente que roda a chamada do streaming. O chamador controla o ciclo de vida do corpo. */
    fun newCall(request: Request): Call = streamClient.newCall(request)

    suspend fun call(request: Request, maxBody: Long): Reply = withContext(Dispatchers.IO) {
        val call = shortClient.newCall(request)
        cancelCallOnCancel({ call.cancel() }) {
            call.execute().use { response ->
                Reply(
                    code = response.code,
                    retryAfter = response.header(CodexContract.RETRY_AFTER_HEADER),
                    body = response.body.readLimited(maxBody),
                )
            }
        }
    }

    suspend fun postToken(form: FormBody): TokenCall {
        val request = Request.Builder()
            .url(endpoints.token)
            .header("Accept", "application/json")
            .post(form)
            .build()
        val reply = call(request, CodexContract.MAX_TOKEN_RESPONSE_BYTES)
        return when {
            reply.code in 200..299 -> TokenCall.Ok(reply.json())
            reply.code >= 500 -> TokenCall.ServerError(reply.code)
            else -> TokenCall.Rejected(reply.code, errorCodeOf(reply.body))
        }
    }

    /** Revogação: 200 vazio é sucesso, inclusive para token já inválido (documentado). */
    suspend fun revoke(form: FormBody): Reply {
        val request = Request.Builder()
            .url(endpoints.revocation)
            .header("Accept", "application/json")
            .post(form)
            .build()
        return call(request, CodexContract.MAX_TOKEN_RESPONSE_BYTES)
    }

    suspend fun jwks(): JsonArray {
        val request = Request.Builder().url(endpoints.jwks).header("Accept", "application/json").get().build()
        val reply = call(request, CodexContract.MAX_JWKS_BYTES)
        if (reply.code !in 200..299) protocol("JWKS indisponível")
        val keys = reply.json()["keys"] as? JsonArray ?: protocol("JWKS sem chaves")
        return keys
    }
}
