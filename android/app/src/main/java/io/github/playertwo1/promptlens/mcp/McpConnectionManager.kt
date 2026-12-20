package io.github.playertwo1.promptlens.mcp

import io.github.playertwo1.promptlens.tasks.TaskRuntimeCatalog
import io.github.playertwo1.promptlens.tasks.TaskRuntimeStatus
import java.net.URI
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.put
import okhttp3.Call
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody

/**
 * Gerenciador de conexões MCP (A4j).
 * - HTTPS remoto (JSON-RPC 2.0 sobre OkHttp), rejeitando HTTP plano inseguro (exceto localhost de teste).
 * - Credenciais isoladas por servidor.
 * - Execução local restrita ao catálogo validado do LocalTaskExecutor (bloqueia binários arbitrários).
 */
class McpConnectionManager(
    private val baseClient: OkHttpClient = OkHttpClient(),
) {
    private val credentials = ConcurrentHashMap<String, String>()
    private val activeCalls = ConcurrentHashMap<String, MutableSet<Call>>()
    private val requestIdCounter = AtomicLong(1L)
    private val json = Json { ignoreUnknownKeys = true }

    fun setCredential(serverId: String, token: String) {
        if (token.isBlank()) throw McpValidationException("Token não pode ser vazio.")
        credentials[serverId] = token
    }

    fun clearCredential(serverId: String) {
        credentials.remove(serverId)
    }

    fun cancelServerCalls(serverId: String) {
        val calls = activeCalls.remove(serverId) ?: return
        synchronized(calls) {
            calls.forEach { it.cancel() }
            calls.clear()
        }
    }

    suspend fun callRemoteTool(
        server: McpServerEntry,
        toolName: String,
        arguments: JsonObject = buildJsonObject {},
        timeoutMs: Long = 10_000L,
    ): McpCallResult = withContext(Dispatchers.IO) {
        if (server.transport != McpTransport.HTTPS_REMOTE) {
            throw McpValidationException("Servidor '${server.name}' não é HTTPS_REMOTE.")
        }
        val url = server.endpointUrl ?: throw McpValidationException("Endpoint ausente para '${server.name}'.")
        validateEndpointSecurity(url)

        val payload = buildJsonObject {
            put("jsonrpc", "2.0")
            put("id", requestIdCounter.getAndIncrement())
            put("method", "tools/call")
            put(
                "params",
                buildJsonObject {
                    put("name", toolName)
                    put("arguments", arguments)
                },
            )
        }.toString()

        val requestBuilder = Request.Builder()
            .url(url)
            .post(payload.toRequestBody("application/json; charset=utf-8".toMediaType()))
            .header("Accept", "application/json")

        credentials[server.id]?.let { token ->
            requestBuilder.header("Authorization", "Bearer $token")
        }

        val client = baseClient.newBuilder()
            .callTimeout(timeoutMs, TimeUnit.MILLISECONDS)
            .build()
        val call = client.newCall(requestBuilder.build())
        val serverCalls = activeCalls.computeIfAbsent(server.id) { ConcurrentHashMap.newKeySet() }
        serverCalls.add(call)

        try {
            call.execute().use { response ->
                val body = response.body?.string().orEmpty()
                if (!response.isSuccessful) {
                    return@withContext McpCallResult(
                        success = false,
                        errorMessage = "HTTP ${response.code}: ${response.message}",
                    )
                }
                val parsed = runCatching { json.parseToJsonElement(body).jsonObject }.getOrNull()
                val rpcError = parsed?.get("error")
                if (rpcError != null) {
                    return@withContext McpCallResult(
                        success = false,
                        errorMessage = rpcError.toString(),
                    )
                }
                McpCallResult(success = true, resultJson = body)
            }
        } catch (e: Exception) {
            McpCallResult(success = false, errorMessage = e.message ?: "Erro de conexão MCP")
        } finally {
            serverCalls.remove(call)
        }
    }

    fun validateLocalExecution(server: McpServerEntry): String {
        if (server.transport != McpTransport.LOCAL_RESTRICTED) {
            throw McpValidationException("Servidor '${server.name}' não é LOCAL_RESTRICTED.")
        }
        val command = server.localCommand?.trim().orEmpty()
        val runtime = TaskRuntimeCatalog.resolve(command)
        if (runtime == null || runtime.status == TaskRuntimeStatus.INCOMPATIBLE) {
            throw McpSecurityException(
                "Binário ou comando local arbitrário '$command' bloqueado no Android. Use apenas runtimes compatíveis do LocalTaskExecutor.",
            )
        }
        return command
    }

    private fun validateEndpointSecurity(url: String) {
        val uri = runCatching { URI(url) }.getOrNull()
            ?: throw McpValidationException("URL MCP inválida: '$url'.")
        val scheme = uri.scheme?.lowercase()
        val host = uri.host?.lowercase().orEmpty()
        val isLocalhost = host == "localhost" ||
            host == "127.0.0.1" ||
            host == "::1" ||
            runCatching { java.net.InetAddress.getByName(host).isLoopbackAddress }.getOrDefault(false)
        if (scheme != "https" && !(scheme == "http" && isLocalhost)) {
            throw McpSecurityException("Transporte HTTP inseguro rejeitado para '$url'. Use HTTPS.")
        }
    }
}
