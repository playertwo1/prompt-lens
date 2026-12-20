package io.github.playertwo1.promptlens.mcp

import io.github.playertwo1.promptlens.tasks.TaskRuntimeCatalog
import io.github.playertwo1.promptlens.tasks.TaskRuntimeStatus
import java.io.IOException
import java.net.URI
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import okhttp3.Call
import okhttp3.Callback
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response

/**
 * Gerenciador de conexões MCP (A4j) compatível com Streamable HTTP (2025-03-26).
 * - HTTPS remoto (JSON-RPC 2.0 sobre OkHttp com suporte a JSON e SSE), rejeitando HTTP plano inseguro (exceto localhost de teste).
 * - Handshake `initialize` + `notifications/initialized`, rastreamento de `Mcp-Session-Id` e recuperação em HTTP 404.
 * - Descoberta paginada de ferramentas via `tools/list` (`nextCursor`).
 * - Credenciais isoladas por servidor.
 * - Execução local restrita ao catálogo validado do LocalTaskExecutor (bloqueia binários arbitrários).
 */
class McpConnectionManager(
    private val baseClient: OkHttpClient = OkHttpClient(),
) {
    private val credentials = ConcurrentHashMap<String, String>()
    private val sessionIds = ConcurrentHashMap<String, String>()
    private val initializedServers = ConcurrentHashMap.newKeySet<String>()
    private val serverEndpoints = ConcurrentHashMap<String, String>()
    private val initLocks = ConcurrentHashMap<String, Mutex>()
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

    fun sessionIdFor(serverId: String): String? = sessionIds[serverId]

    fun cancelServerCalls(serverId: String) {
        val calls = activeCalls.remove(serverId) ?: return
        synchronized(calls) {
            calls.forEach { it.cancel() }
            calls.clear()
        }
    }

    /**
     * Cancela requisições ativas, limpa o estado de sessão/`Mcp-Session-Id` e envia
     * uma requisição HTTP DELETE best-effort quando havia um `Mcp-Session-Id` ativo.
     */
    fun disconnect(serverId: String, endpointUrl: String? = null) {
        cancelServerCalls(serverId)
        initializedServers.remove(serverId)
        val sessionId = sessionIds.remove(serverId)
        val url = endpointUrl ?: serverEndpoints.remove(serverId)
        if (sessionId.isNullOrBlank() || url.isNullOrBlank()) return
        if (runCatching { validateEndpointSecurity(url) }.isFailure) return

        val request = buildDeleteRequest(serverId, url, sessionId)
        val client = baseClient.newBuilder()
            .callTimeout(DELETE_TIMEOUT_MS, TimeUnit.MILLISECONDS)
            .build()
        client.newCall(request).enqueue(
            object : Callback {
                override fun onFailure(call: Call, e: IOException) = Unit
                override fun onResponse(call: Call, response: Response) {
                    response.close()
                }
            },
        )
    }

    /**
     * Variante suspensa de [disconnect] que aguarda a conclusão best-effort do HTTP DELETE.
     */
    suspend fun disconnectAndAwait(
        serverId: String,
        endpointUrl: String? = null,
        timeoutMs: Long = DELETE_TIMEOUT_MS,
    ) = withContext(Dispatchers.IO) {
        cancelServerCalls(serverId)
        initializedServers.remove(serverId)
        val sessionId = sessionIds.remove(serverId)
        val url = endpointUrl ?: serverEndpoints.remove(serverId)
        if (sessionId.isNullOrBlank() || url.isNullOrBlank()) return@withContext
        if (runCatching { validateEndpointSecurity(url) }.isFailure) return@withContext

        val request = buildDeleteRequest(serverId, url, sessionId)
        val client = baseClient.newBuilder()
            .callTimeout(timeoutMs, TimeUnit.MILLISECONDS)
            .build()
        runCatching {
            client.newCall(request).execute().use { /* best-effort */ }
        }
    }

    /**
     * Executa `initialize` + `notifications/initialized`, descobre todas as páginas de `tools/list`
     * e atualiza [catalogStore] (quando informado) para `CONNECTED` ou `ERROR`.
     */
    suspend fun discoverTools(
        server: McpServerEntry,
        catalogStore: McpCatalogStore? = null,
        timeoutMs: Long = DEFAULT_TIMEOUT_MS,
    ): McpDiscoveryResult = withContext(Dispatchers.IO) {
        val url = requireRemoteEndpoint(server)
        serverEndpoints[server.id] = url

        val tools = mutableListOf<McpToolDescriptor>()
        val seenCursors = mutableSetOf<String>()
        var cursor: String? = null
        var pageCount = 0

        while (true) {
            if (pageCount >= MAX_TOOLS_LIST_PAGES) {
                val err = "Limite máximo de páginas ($MAX_TOOLS_LIST_PAGES) excedido em tools/list."
                markCatalogError(catalogStore, server.id)
                return@withContext McpDiscoveryResult(success = false, errorMessage = err)
            }
            pageCount += 1

            val params = buildJsonObject {
                if (!cursor.isNullOrBlank()) {
                    put("cursor", cursor)
                }
            }
            val outcome = executeRpcWithSessionRecovery(
                server = server,
                url = url,
                method = "tools/list",
                params = params,
                timeoutMs = timeoutMs,
            )
            if (!outcome.success || outcome.responseObject == null) {
                markCatalogError(catalogStore, server.id)
                return@withContext McpDiscoveryResult(
                    success = false,
                    errorMessage = outcome.errorMessage ?: "Falha ao listar ferramentas MCP.",
                )
            }

            val resultObj = outcome.responseObject["result"]?.let {
                runCatching { it.jsonObject }.getOrNull()
            }
            if (resultObj == null) {
                markCatalogError(catalogStore, server.id)
                return@withContext McpDiscoveryResult(
                    success = false,
                    errorMessage = "Resposta tools/list sem objeto 'result'.",
                )
            }

            val toolsArray = resultObj["tools"]?.let { runCatching { it.jsonArray }.getOrNull() }
            if (toolsArray != null) {
                for (element in toolsArray) {
                    val toolObj = runCatching { element.jsonObject }.getOrNull() ?: continue
                    val name = toolObj["name"]?.jsonPrimitive?.contentOrNull?.trim().orEmpty()
                    if (name.isEmpty()) continue
                    val description = toolObj["description"]?.jsonPrimitive?.contentOrNull.orEmpty()
                    val isWrite = extractWriteHint(toolObj)
                    tools.add(
                        McpToolDescriptor(
                            name = name,
                            description = description,
                            isWriteOperation = isWrite,
                        ),
                    )
                }
            }

            val nextCursor = resultObj["nextCursor"]
                ?.takeUnless { it is JsonNull }
                ?.let { runCatching { it.jsonPrimitive.contentOrNull }.getOrNull() }
                ?.takeIf { it.isNotBlank() }

            if (nextCursor == null) {
                break
            }
            if (!seenCursors.add(nextCursor)) {
                val err = "Cursor repetido detectado na paginação de tools/list."
                markCatalogError(catalogStore, server.id)
                return@withContext McpDiscoveryResult(success = false, errorMessage = err)
            }
            cursor = nextCursor
        }

        if (catalogStore != null && catalogStore.get(server.id) != null) {
            catalogStore.updateDiscoveredTools(
                id = server.id,
                tools = tools.toList(),
                state = McpServerState.CONNECTED,
            )
        }
        McpDiscoveryResult(success = true, tools = tools.toList())
    }

    suspend fun callRemoteTool(
        server: McpServerEntry,
        toolName: String,
        arguments: JsonObject = buildJsonObject {},
        timeoutMs: Long = DEFAULT_TIMEOUT_MS,
    ): McpCallResult = withContext(Dispatchers.IO) {
        val url = requireRemoteEndpoint(server)
        serverEndpoints[server.id] = url

        val params = buildJsonObject {
            put("name", toolName)
            put("arguments", arguments)
        }
        val outcome = executeRpcWithSessionRecovery(
            server = server,
            url = url,
            method = "tools/call",
            params = params,
            timeoutMs = timeoutMs,
        )
        if (!outcome.success) {
            return@withContext McpCallResult(
                success = false,
                errorMessage = outcome.errorMessage ?: "Erro de conexão MCP",
            )
        }
        McpCallResult(
            success = true,
            resultJson = outcome.responseObject?.toString() ?: outcome.rawBody,
        )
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

    private suspend fun executeRpcWithSessionRecovery(
        server: McpServerEntry,
        url: String,
        method: String,
        params: JsonObject,
        timeoutMs: Long,
    ): RpcOutcome {
        val initErr = ensureSessionInitialized(server.id, url, timeoutMs, forceReinit = false)
        if (initErr != null) {
            return RpcOutcome(success = false, errorMessage = initErr)
        }

        val firstAttempt = sendJsonRpcRequest(server.id, url, method, params, timeoutMs)
        if (firstAttempt.httpStatusCode == 404) {
            // Sessão remota expirou: limpa estado, reinicializa uma vez e repete a chamada.
            initializedServers.remove(server.id)
            sessionIds.remove(server.id)
            val reinitErr = ensureSessionInitialized(server.id, url, timeoutMs, forceReinit = true)
            if (reinitErr != null) {
                return RpcOutcome(success = false, errorMessage = reinitErr)
            }
            return sendJsonRpcRequest(server.id, url, method, params, timeoutMs)
        }
        return firstAttempt
    }

    private suspend fun ensureSessionInitialized(
        serverId: String,
        url: String,
        timeoutMs: Long,
        forceReinit: Boolean,
    ): String? {
        if (!forceReinit && serverId in initializedServers) return null
        val lock = initLocks.computeIfAbsent(serverId) { Mutex() }
        return lock.withLock {
            if (!forceReinit && serverId in initializedServers) return@withLock null
            initializedServers.remove(serverId)
            sessionIds.remove(serverId)

            val initParams = buildJsonObject {
                put("protocolVersion", PROTOCOL_VERSION)
                put("capabilities", buildJsonObject {})
                put(
                    "clientInfo",
                    buildJsonObject {
                        put("name", CLIENT_NAME)
                        put("version", CLIENT_VERSION)
                    },
                )
            }

            val initOutcome = sendJsonRpcRequest(
                serverId = serverId,
                url = url,
                method = "initialize",
                params = initParams,
                timeoutMs = timeoutMs,
                captureSessionId = true,
            )
            if (!initOutcome.success) {
                return@withLock initOutcome.errorMessage ?: "Falha no handshake initialize MCP."
            }

            val notifyErr = sendNotification(
                serverId = serverId,
                url = url,
                method = "notifications/initialized",
                timeoutMs = timeoutMs,
            )
            if (notifyErr != null) {
                sessionIds.remove(serverId)
                return@withLock notifyErr
            }

            initializedServers.add(serverId)
            null
        }
    }

    private fun sendJsonRpcRequest(
        serverId: String,
        url: String,
        method: String,
        params: JsonObject,
        timeoutMs: Long,
        captureSessionId: Boolean = false,
    ): RpcOutcome {
        val requestId = requestIdCounter.getAndIncrement()
        val payload = buildJsonObject {
            put("jsonrpc", "2.0")
            put("id", requestId)
            put("method", method)
            put("params", params)
        }.toString()

        val request = buildPostRequest(serverId, url, payload)
        val client = baseClient.newBuilder()
            .callTimeout(timeoutMs, TimeUnit.MILLISECONDS)
            .build()
        val call = client.newCall(request)
        val serverCalls = activeCalls.computeIfAbsent(serverId) { ConcurrentHashMap.newKeySet() }
        serverCalls.add(call)

        return try {
            call.execute().use { response ->
                if (captureSessionId) {
                    val returnedSessionId = response.header(SESSION_ID_HEADER)?.trim()
                    if (!returnedSessionId.isNullOrEmpty()) {
                        sessionIds[serverId] = returnedSessionId
                    }
                }
                if (!response.isSuccessful) {
                    return RpcOutcome(
                        success = false,
                        httpStatusCode = response.code,
                        errorMessage = "HTTP ${response.code}: ${response.message}",
                    )
                }

                val contentType = response.header("Content-Type").orEmpty()
                val parsed = if (contentType.contains("text/event-stream", ignoreCase = true)) {
                    parseSseResponse(response, requestId)
                } else {
                    parseJsonResponse(response.body?.string().orEmpty(), requestId)
                }

                if (parsed.responseObject == null) {
                    return RpcOutcome(
                        success = false,
                        httpStatusCode = response.code,
                        errorMessage = parsed.errorMessage ?: "Resposta JSON-RPC MCP inválida.",
                    )
                }

                val rpcError = parsed.responseObject["error"]?.takeUnless { it is JsonNull }
                if (rpcError != null) {
                    return RpcOutcome(
                        success = false,
                        httpStatusCode = response.code,
                        errorMessage = rpcError.toString(),
                    )
                }

                RpcOutcome(
                    success = true,
                    httpStatusCode = response.code,
                    responseObject = parsed.responseObject,
                    rawBody = parsed.rawBody,
                )
            }
        } catch (e: Exception) {
            RpcOutcome(
                success = false,
                errorMessage = e.message ?: "Erro de conexão MCP",
            )
        } finally {
            serverCalls.remove(call)
        }
    }

    private fun sendNotification(
        serverId: String,
        url: String,
        method: String,
        timeoutMs: Long,
    ): String? {
        val payload = buildJsonObject {
            put("jsonrpc", "2.0")
            put("method", method)
        }.toString()

        val request = buildPostRequest(serverId, url, payload)
        val client = baseClient.newBuilder()
            .callTimeout(timeoutMs, TimeUnit.MILLISECONDS)
            .build()
        val call = client.newCall(request)
        val serverCalls = activeCalls.computeIfAbsent(serverId) { ConcurrentHashMap.newKeySet() }
        serverCalls.add(call)

        return try {
            call.execute().use { response ->
                if (!response.isSuccessful) {
                    "HTTP ${response.code}: ${response.message}"
                } else {
                    null
                }
            }
        } catch (e: Exception) {
            e.message ?: "Erro ao enviar notificação MCP"
        } finally {
            serverCalls.remove(call)
        }
    }

    private fun buildPostRequest(serverId: String, url: String, payload: String): Request {
        val builder = Request.Builder()
            .url(url)
            .post(payload.toRequestBody(JSON_MEDIA_TYPE))
            .header("Accept", ACCEPT_HEADER)
            .header("Content-Type", "application/json")

        credentials[serverId]?.let { token ->
            builder.header("Authorization", "Bearer $token")
        }
        sessionIds[serverId]?.let { sessionId ->
            builder.header(SESSION_ID_HEADER, sessionId)
        }
        return builder.build()
    }

    private fun buildDeleteRequest(serverId: String, url: String, sessionId: String): Request {
        val builder = Request.Builder()
            .url(url)
            .delete()
            .header("Accept", ACCEPT_HEADER)
            .header(SESSION_ID_HEADER, sessionId)

        credentials[serverId]?.let { token ->
            builder.header("Authorization", "Bearer $token")
        }
        return builder.build()
    }

    private fun parseJsonResponse(body: String, requestId: Long): ParsedRpc {
        val element = runCatching { json.parseToJsonElement(body) }.getOrNull()
            ?: return ParsedRpc(errorMessage = "Corpo JSON-RPC inválido.")
        return when (element) {
            is JsonObject -> {
                if (matchesRequestId(element, requestId) ||
                    element.containsKey("result") ||
                    element.containsKey("error")
                ) {
                    ParsedRpc(responseObject = element, rawBody = body)
                } else {
                    ParsedRpc(errorMessage = "Resposta JSON-RPC sem resultado para id=$requestId.")
                }
            }
            is JsonArray -> {
                val match = element.firstOrNull { item ->
                    item is JsonObject && matchesRequestId(item, requestId)
                } as? JsonObject
                if (match != null) {
                    ParsedRpc(responseObject = match, rawBody = match.toString())
                } else {
                    ParsedRpc(errorMessage = "Nenhuma resposta JSON-RPC com id=$requestId no lote.")
                }
            }
            else -> ParsedRpc(errorMessage = "Resposta JSON-RPC inesperada.")
        }
    }

    private fun parseSseResponse(response: Response, requestId: Long): ParsedRpc {
        val body = response.body ?: return ParsedRpc(errorMessage = "Corpo SSE vazio.")
        val reader = body.charStream().buffered()
        val dataLines = mutableListOf<String>()

        fun processBufferedEvent(): ParsedRpc? {
            if (dataLines.isEmpty()) return null
            val payload = dataLines.joinToString("\n").trim()
            dataLines.clear()
            if (payload.isEmpty() || payload == "[DONE]") return null
            val element = runCatching { json.parseToJsonElement(payload) }.getOrNull() ?: return null
            return extractMatchingFromElement(element, requestId)
        }

        var line: String?
        while (reader.readLine().also { line = it } != null) {
            val current = line!!
            if (current.isEmpty()) {
                val found = processBufferedEvent()
                if (found != null) return found
                continue
            }
            if (current.startsWith(":")) continue
            if (current.startsWith("data:")) {
                val value = current.removePrefix("data:").let {
                    if (it.startsWith(" ")) it.substring(1) else it
                }
                dataLines.add(value)
            }
        }

        val trailing = processBufferedEvent()
        if (trailing != null) return trailing

        return ParsedRpc(errorMessage = "Stream SSE encerrado sem resposta JSON-RPC para id=$requestId.")
    }

    private fun extractMatchingFromElement(element: JsonElement, requestId: Long): ParsedRpc? {
        return when (element) {
            is JsonObject -> {
                if (matchesRequestId(element, requestId)) {
                    ParsedRpc(responseObject = element, rawBody = element.toString())
                } else {
                    null
                }
            }
            is JsonArray -> {
                val match = element.firstOrNull { item ->
                    item is JsonObject && matchesRequestId(item, requestId)
                } as? JsonObject
                match?.let { ParsedRpc(responseObject = it, rawBody = it.toString()) }
            }
            else -> null
        }
    }

    private fun matchesRequestId(obj: JsonObject, requestId: Long): Boolean {
        val idPrimitive = obj["id"] as? JsonPrimitive ?: return false
        val numericId = idPrimitive.longOrNull
        if (numericId != null) return numericId == requestId
        return idPrimitive.contentOrNull == requestId.toString()
    }

    private fun extractWriteHint(toolObj: JsonObject): Boolean {
        val annotations = toolObj["annotations"]?.let { runCatching { it.jsonObject }.getOrNull() }
        if (annotations != null) {
            val destructive = annotations["destructiveHint"]?.jsonPrimitive?.booleanOrNull
            if (destructive == true) return true
            val readOnly = annotations["readOnlyHint"]?.jsonPrimitive?.booleanOrNull
            if (readOnly != null) return !readOnly
        }
        val explicitWrite = toolObj["isWriteOperation"]?.jsonPrimitive?.booleanOrNull
            ?: toolObj["is_write_operation"]?.jsonPrimitive?.booleanOrNull
        return explicitWrite ?: false
    }

    private fun markCatalogError(catalogStore: McpCatalogStore?, serverId: String) {
        if (catalogStore != null && catalogStore.get(serverId) != null) {
            catalogStore.setState(serverId, McpServerState.ERROR)
        }
    }

    private fun requireRemoteEndpoint(server: McpServerEntry): String {
        if (server.transport != McpTransport.HTTPS_REMOTE) {
            throw McpValidationException("Servidor '${server.name}' não é HTTPS_REMOTE.")
        }
        val url = server.endpointUrl ?: throw McpValidationException("Endpoint ausente para '${server.name}'.")
        validateEndpointSecurity(url)
        return url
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

    private data class RpcOutcome(
        val success: Boolean,
        val httpStatusCode: Int? = null,
        val responseObject: JsonObject? = null,
        val rawBody: String? = null,
        val errorMessage: String? = null,
    )

    private data class ParsedRpc(
        val responseObject: JsonObject? = null,
        val rawBody: String? = null,
        val errorMessage: String? = null,
    )

    companion object {
        const val PROTOCOL_VERSION = "2025-03-26"
        const val ACCEPT_HEADER = "application/json, text/event-stream"
        const val SESSION_ID_HEADER = "Mcp-Session-Id"
        const val MAX_TOOLS_LIST_PAGES = 20
        private const val CLIENT_NAME = "PromptLens"
        private const val CLIENT_VERSION = "0.3.0"
        private const val DEFAULT_TIMEOUT_MS = 10_000L
        private const val DELETE_TIMEOUT_MS = 5_000L
        private val JSON_MEDIA_TYPE = "application/json".toMediaType()
    }
}
