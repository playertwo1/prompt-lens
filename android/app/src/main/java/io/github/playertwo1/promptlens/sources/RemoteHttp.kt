package io.github.playertwo1.promptlens.sources

import java.io.IOException
import java.net.ConnectException
import java.net.NoRouteToHostException
import java.net.UnknownHostException
import java.util.Collections
import java.util.IdentityHashMap
import kotlinx.coroutines.runInterruptible
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response

/** Não houve token porque o aparelho está sem rede. */
class TokenOfflineException : IOException("sem rede para confirmar o acesso")

/**
 * Leitura HTTP autenticada, comum às origens.
 *
 * - [token] devolve nulo quando só a pessoa pode reautorizar, lança [TokenOfflineException] sem rede e outra
 *   [IOException] quando não há como saber agora. Só a falta de rede permite oferecer uma cópia guardada.
 * - Tempo esgotado, TLS e queda no meio da resposta não provam falta de rede: viram falha, sem liberar cópia.
 * - Um 401 pede token novo uma única vez; o segundo vira [SourceState.ReauthRequired].
 * - Não segue redirecionamento para outra origem levando `Authorization`.
 * - Cancelar a corrotina derruba a chamada. Nunca registra token nem conteúdo.
 */
internal class RemoteHttp(
    private val token: suspend (forceRefresh: Boolean) -> String?,
    client: OkHttpClient,
    private val headers: Map<String, String> = emptyMap(),
    private val mapError: (Response) -> SourceState,
) {
    private val httpClient: OkHttpClient = client.newBuilder()
        .followRedirects(false)
        .followSslRedirects(false)
        .retryOnConnectionFailure(false)
        .build()

    suspend fun <T> get(
        url: String,
        extraHeaders: Map<String, String> = emptyMap(),
        onSuccess: (Response) -> RemoteResult<T>,
    ): RemoteResult<T> = try {
        fetch(url, headers + extraHeaders, onSuccess)
    } catch (error: IOException) {
        if (isOfflineFailure(error)) {
            RemoteResult.Failure(SourceState.Offline(copiaDe = null))
        } else {
            failed(reason = NETWORK)
        }
    }

    private suspend fun <T> fetch(
        url: String,
        sent: Map<String, String>,
        onSuccess: (Response) -> RemoteResult<T>,
    ): RemoteResult<T> {
        for (force in listOf(false, true)) {
            val accessToken = try {
                token(force)?.takeIf { it.isNotBlank() } ?: break
            } catch (error: IOException) {
                // Depois de um 401 a origem respondeu, então não é falta de rede.
                if (error is TokenOfflineException && !force) throw error
                return failed(reason = "token_unavailable")
            }
            // Nulo = 401.
            try {
                runInterruptible { execute(url, accessToken, sent, onSuccess) }?.let { return it }
            } catch (error: IOException) {
                // A origem já tinha recusado o primeiro token: a rede existe e o acesso está em dúvida.
                if (force) return failed(reason = NETWORK) else throw error
            }
        }
        return RemoteResult.Failure(SourceState.ReauthRequired)
    }

    private fun <T> execute(
        startUrl: String,
        accessToken: String,
        sent: Map<String, String>,
        onSuccess: (Response) -> RemoteResult<T>,
    ): RemoteResult<T>? {
        var url = startUrl.toHttpUrlOrNull() ?: return failed(reason = "invalid_url")
        repeat(MAX_SAME_HOST_REDIRECTS + 1) {
            val request = Request.Builder().url(url).get()
            sent.forEach { (name, value) -> request.header(name, value) }
            request.header("Authorization", "Bearer $accessToken")
            httpClient.newCall(request.build()).execute().use { res ->
                if (res.code !in REDIRECT_CODES) {
                    return when {
                        res.isSuccessful -> onSuccess(res)
                        res.code == 401 -> null
                        else -> RemoteResult.Failure(mapError(res))
                    }
                }
                val location = res.header("Location") ?: return failed(res.code, "redirect_without_location")
                val target = url.resolve(location) ?: return failed(res.code, "invalid_redirect")
                if (!isSameOrigin(url, target)) return failed(res.code, "cross_host_redirect_blocked")
                url = target
            }
        }
        return failed(reason = "too_many_redirects")
    }

    /**
     * Só considera falta de rede quando a falha final e todas as tentativas suprimidas pelo OkHttp
     * são de conexão/DNS. Se uma tentativa anterior chegou a falar com o servidor (ex.: queda ou
     * timeout) antes de o OkHttp tentar outro endereço IP, não é offline.
     */
    private fun isOfflineFailure(
        error: Throwable,
        seen: MutableSet<Throwable> = Collections.newSetFromMap(IdentityHashMap()),
    ): Boolean {
        if (!seen.add(error)) return true
        if (!isOfflineException(error)) return false
        var current: Throwable? = error
        while (current != null) {
            for (suppressed in current.suppressed) {
                if (!isOfflineFailure(suppressed, seen)) return false
            }
            val next = current.cause ?: break
            if (!seen.add(next)) break
            current = next
        }
        return true
    }

    private fun isOfflineException(error: Throwable): Boolean =
        error is TokenOfflineException ||
            error is UnknownHostException ||
            error is ConnectException ||
            error is NoRouteToHostException

    private fun failed(code: Int? = null, reason: String) = RemoteResult.Failure(SourceState.Failed(code, reason))

    private fun isSameOrigin(a: HttpUrl, b: HttpUrl): Boolean =
        a.scheme == b.scheme && a.host == b.host && a.port == b.port

    companion object {
        const val NETWORK = "network"
        private const val MAX_SAME_HOST_REDIRECTS = 3
        private val REDIRECT_CODES = setOf(301, 302, 303, 307, 308)
    }
}
