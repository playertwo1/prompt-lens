package io.github.playertwo1.promptlens.codex

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.channelFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import okhttp3.Call
import okhttp3.FormBody
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okhttp3.ResponseBody
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference

/**
 * Chamadas autenticadas: modelos, resposta em streaming e revogação.
 * Refresh é single-flight por conta (Mutex) e grava o refresh novo antes de usá-lo.
 */
class CodexClient(
    private val endpoints: CodexEndpoints = CodexEndpoints(),
    private val vault: CodexVault,
    http: OkHttpClient,
    private val clock: CodexClock = CodexClock.SYSTEM,
) {
    private val transport = CodexTransport(endpoints, http)
    private val locks = ConcurrentHashMap<String, Mutex>()

    /** Lista modelos com visibility = list, na ordem do servidor. Lança [CodexException] em falha. */
    suspend fun models(accountId: String): List<CodexModel> {
        try {
            var tokens = fresh(accountId, stale = null)
            var reply = transport.call(modelsRequest(tokens.access), CodexContract.MAX_TOKEN_RESPONSE_BYTES)
            if (reply.code == 401) {
                tokens = fresh(accountId, stale = tokens.access)
                reply = transport.call(modelsRequest(tokens.access), CodexContract.MAX_TOKEN_RESPONSE_BYTES)
                if (reply.code == 401) throw CodexException(CodexError.ReauthRequired)
            }
            if (reply.code !in 200..299) {
                throw CodexException(httpError(reply.code, reply.body, reply.retryAfter))
            }
            val list = reply.json()["models"] as? JsonArray ?: protocol("lista de modelos ausente")
            return list.mapNotNull { element ->
                val model = element as? JsonObject ?: return@mapNotNull null
                if (model.str("visibility") != "list") return@mapNotNull null
                val slug = model.str("slug") ?: return@mapNotNull null
                CodexModel(slug = slug, displayName = model.str("display_name") ?: slug)
            }
        } catch (e: IOException) {
            throw CodexException(CodexError.Network(outcomeUnknown = false))
        }
    }

    /**
     * Resposta em streaming. Cancelar o Flow cancela a chamada HTTP. Nunca repete depois de o
     * corpo ter sido enviado; a única repetição é após um 401 (rejeitado com certeza).
     */
    fun respond(accountId: String, request: CodexRequest): Flow<CodexEvent> = channelFlow {
        withContext(Dispatchers.IO) {
            val cancelled = AtomicBoolean(false)
            val activeCall = AtomicReference<Call?>(null)
            try {
                cancelCallOnCancel({
                    cancelled.set(true)
                    activeCall.get()?.cancel()
                }) {
                    runRespond(accountId, request, cancelled, activeCall) { send(it) }
                }
            } catch (e: CodexException) {
                if (isActive) send(CodexEvent.Failed(e.error))
            } catch (e: IOException) {
                if (isActive) send(CodexEvent.Failed(CodexError.Network(outcomeUnknown = ioOutcomeUnknown(e))))
            }
        }
    }

    /**
     * Revoga o refresh no servidor e apaga os tokens locais. A conta e o client_id continuam salvos.
     * Tudo ocorre sob o lock da conta; a limpeza local roda em finally, mesmo se a corrotina for cancelada.
     */
    suspend fun signOut(accountId: String): SignOutResult = lockFor(accountId).withLock {
        try {
            val entry = vault.loadEntry(accountId)
            val tokens = entry?.tokens
            if (entry == null || tokens == null) {
                SignOutResult.Revoked
            } else {
                val error = revokeWithRetry(entry.account.clientId, tokens.refresh)
                if (error == null) SignOutResult.Revoked else SignOutResult.LocalOnly(error)
            }
        } finally {
            withContext(NonCancellable) { vault.clearTokens(accountId) }
        }
    }

    /** Esquece a conta: revoga o refresh no servidor e apaga a conta e o client_id salvo em uma única escrita. */
    suspend fun forget(accountId: String): SignOutResult = lockFor(accountId).withLock {
        val entry = vault.loadEntry(accountId)
        forgetLocked(accountId, entry)
    }

    /**
     * Esquece a conta se ela existir no cofre, retornando `null` caso contrário.
     * Evita uma leitura extra do cofre antes da remoção.
     */
    suspend fun forgetIfPresent(accountId: String): SignOutResult? = lockFor(accountId).withLock {
        val entry = vault.loadEntry(accountId) ?: return@withLock null
        forgetLocked(accountId, entry)
    }

    private suspend fun forgetLocked(accountId: String, entry: CodexAccountEntry?): SignOutResult = try {
        val tokens = entry?.tokens
        if (entry == null || tokens == null) {
            SignOutResult.Revoked
        } else {
            val error = revokeWithRetry(entry.account.clientId, tokens.refresh)
            if (error == null) SignOutResult.Revoked else SignOutResult.LocalOnly(error)
        }
    } finally {
        withContext(NonCancellable) { vault.remove(accountId) }
    }

    /** Indica se há tokens guardados para a conta. */
    suspend fun isSignedIn(accountId: String): Boolean = vault.load(accountId) != null

    private fun lockFor(accountId: String): Mutex = locks.getOrPut(accountId) { Mutex() }

    /** Devolve tokens válidos. Com [stale], só renova se o access usado ainda for o atual (single-flight 401). */
    private suspend fun fresh(accountId: String, stale: String?): CodexTokens = lockFor(accountId).withLock {
        val entry = vault.loadEntry(accountId) ?: throw CodexException(CodexError.NotSignedIn)
        val current = entry.tokens ?: throw CodexException(CodexError.NotSignedIn)
        val needsRefresh = if (stale != null) {
            current.access == stale
        } else {
            current.expiresAtEpochMs - clock.nowMs() <= CodexContract.REFRESH_MARGIN_MS
        }
        if (needsRefresh) refresh(entry.account, current) else current
    }

    /**
     * Troca o refresh. Roda em NonCancellable: se o servidor já rotacionou o refresh, o novo precisa ser
     * salvo mesmo que o chamador seja cancelado. O OkHttp de token tem callTimeout finito.
     */
    private suspend fun refresh(account: CodexAccount, current: CodexTokens): CodexTokens = withContext(NonCancellable) {
        val form = FormBody.Builder()
            .add("grant_type", "refresh_token")
            .add("client_id", account.clientId)
            .add("refresh_token", current.refresh)
            .add("resource", endpoints.apiBase)
            .build()
        val call = try {
            transport.postToken(form)
        } catch (e: IOException) {
            // Erro de rede no refresh não apaga tokens; o envio pode ter sido processado.
            throw CodexException(CodexError.Network(outcomeUnknown = true))
        }
        when (call) {
            is TokenCall.Ok -> {
                val json = call.json
                val access = json.str("access_token") ?: protocol("refresh sem access_token")
                val expiresIn = json.long("expires_in")?.takeIf { it > 0 } ?: protocol("refresh sem expires_in")
                val tokens = CodexTokens(
                    access = access,
                    refresh = json.str("refresh_token") ?: current.refresh,
                    idToken = current.idToken,
                    expiresAtEpochMs = clock.nowMs() + expiresIn * 1000,
                )
                vault.save(account, tokens)
                tokens
            }
            is TokenCall.Rejected -> {
                if (call.code != null && call.code in CodexContract.REFRESH_TERMINAL_CODES) {
                    vault.clearTokens(account.id)
                    throw CodexException(CodexError.ReauthRequired)
                }
                protocol("refresh recusado")
            }
            is TokenCall.ServerError -> throw CodexException(CodexError.ServiceUnavailable)
        }
    }

    private suspend fun runRespond(
        accountId: String,
        request: CodexRequest,
        cancelled: AtomicBoolean,
        activeCall: AtomicReference<Call?>,
        emit: suspend (CodexEvent) -> Unit,
    ) {
        val payload = requestBody(request)
        var tokens = fresh(accountId, stale = null)
        currentCoroutineContext().ensureActive()
        var response = open(tokens.access, payload, cancelled, activeCall)
        if (response.code == 401) {
            response.close()
            tokens = fresh(accountId, stale = tokens.access)
            currentCoroutineContext().ensureActive()
            response = open(tokens.access, payload, cancelled, activeCall)
            if (response.code == 401) {
                response.close()
                throw CodexException(CodexError.ReauthRequired)
            }
        }
        response.use { r ->
            if (r.code !in 200..299) {
                throw CodexException(httpError(r.code, errorBody(r), r.header(CodexContract.RETRY_AFTER_HEADER)))
            }
            val body = r.body ?: protocol("resposta sem corpo")
            streamEvents(body, emit)
        }
    }

    private suspend fun open(
        accessToken: String,
        payload: String,
        cancelled: AtomicBoolean,
        activeCall: AtomicReference<Call?>,
    ): Response {
        val request = Request.Builder()
            .url("${endpoints.apiBase}/responses")
            .header("Authorization", "Bearer $accessToken")
            .header("Accept", "text/event-stream")
            .post(payload.toRequestBody(JSON_MEDIA))
            .build()
        val call = transport.newCall(request)
        activeCall.set(call)
        if (cancelled.get()) {
            call.cancel()
            currentCoroutineContext().ensureActive()
        }
        return call.execute()
    }

    private suspend fun streamEvents(body: ResponseBody, emit: suspend (CodexEvent) -> Unit) {
        val parser = SseParser()
        val text = StringBuilder()
        val stream = body.byteStream()
        val buffer = ByteArray(8192)
        var total = 0L
        var finished = false
        while (!finished) {
            val read = stream.read(buffer)
            if (read < 0) break
            total += read
            if (total > CodexContract.MAX_STREAM_BYTES) protocol("stream acima do limite")
            parser.feed(buffer, 0, read)
            for (event in parser.drain()) {
                if (handleEvent(event, text, emit)) {
                    finished = true
                    break
                }
            }
        }
        // Stream sem response.completed é falha. Após o envio, o resultado é desconhecido.
        if (!finished) emit(CodexEvent.Failed(CodexError.Network(outcomeUnknown = true)))
    }

    /** Retorna true em evento terminal (completed, failed, incomplete ou error). */
    private suspend fun handleEvent(event: SseParser.Event, text: StringBuilder, emit: suspend (CodexEvent) -> Unit): Boolean {
        val obj = try {
            CodexJson.parseToJsonElement(event.data) as? JsonObject
        } catch (e: IllegalArgumentException) {
            null
        } ?: protocol("evento SSE inválido")
        val type = obj.str("type") ?: event.event ?: return false
        when (type) {
            CodexContract.EVENT_CREATED -> obj.obj("response")?.str("id")?.let { emit(CodexEvent.Started(it)) }
            CodexContract.EVENT_TEXT_DELTA -> {
                val delta = obj.str("delta") ?: ""
                text.append(delta)
                emit(CodexEvent.TextDelta(delta))
            }
            CodexContract.EVENT_ITEM_DONE -> {
                val item = obj.obj("item")
                if (item?.str("type") == "function_call") {
                    val call = CodexItem.FunctionCall(
                        callId = item.str("call_id") ?: protocol("function_call sem call_id"),
                        name = item.str("name") ?: protocol("function_call sem name"),
                        argumentsJson = item.str("arguments") ?: "",
                        namespace = item.str(CodexContract.FIELD_NAMESPACE),
                        itemId = item.str("id"),
                    )
                    emit(CodexEvent.ToolCall(call))
                }
            }
            CodexContract.EVENT_COMPLETED -> {
                val response = obj.obj("response")
                val finalText = if (text.isEmpty()) outputText(response) else text.toString()
                emit(CodexEvent.Completed(finalText, usageOf(response)))
                return true
            }
            CodexContract.EVENT_FAILED, CodexContract.EVENT_ERROR -> {
                emit(CodexEvent.Failed(streamError(obj)))
                return true
            }
            CodexContract.EVENT_INCOMPLETE -> {
                emit(CodexEvent.Failed(CodexError.Protocol("resposta incompleta")))
                return true
            }
        }
        return false
    }

    private suspend fun revokeWithRetry(clientId: String, refreshToken: String): CodexError? {
        val form = FormBody.Builder()
            .add("token", refreshToken)
            .add("token_type_hint", "refresh_token")
            .add("client_id", clientId)
            .build()
        var lastError: CodexError = CodexError.Network(outcomeUnknown = true)
        repeat(REVOKE_ATTEMPTS) { attempt ->
            try {
                val reply = transport.revoke(form)
                if (reply.code in 200..299) return null
                if (reply.code < 500) return CodexError.Protocol("revogação recusada")
                lastError = CodexError.ServiceUnavailable
            } catch (e: IOException) {
                lastError = CodexError.Network(outcomeUnknown = true)
            }
            if (attempt < REVOKE_ATTEMPTS - 1) delay(REVOKE_BACKOFF_MS shl attempt)
        }
        return lastError
    }

    private fun modelsRequest(accessToken: String): Request = Request.Builder()
        .url("${endpoints.apiBase}/models")
        .header("Authorization", "Bearer $accessToken")
        .header("Accept", "application/json")
        .get()
        .build()

    private fun errorBody(response: Response): ByteArray = try {
        response.body.readLimited(MAX_ERROR_BODY_BYTES)
    } catch (e: CodexException) {
        ByteArray(0)
    }

    private companion object {
        val JSON_MEDIA = "application/json".toMediaType()
        const val REVOKE_ATTEMPTS = 3
        const val REVOKE_BACKOFF_MS = 250L
        const val MAX_ERROR_BODY_BYTES = 64L * 1024
    }
}

internal fun requestBody(request: CodexRequest): String = buildJsonObject {
    put("model", request.model)
    put("instructions", request.instructions)
    putJsonArray("input") { request.input.forEach { add(itemJson(it)) } }
    if (request.tools.isNotEmpty()) {
        // Documentado em "Defining namespaces": namespace de nível superior com as funções aninhadas.
        putJsonArray("tools") {
            add(
                buildJsonObject {
                    put("type", CodexContract.TOOL_TYPE_NAMESPACE)
                    put("name", request.toolNamespace)
                    put("description", CodexContract.NAMESPACE_DESCRIPTION)
                    putJsonArray("tools") { request.tools.forEach { add(toolJson(it)) } }
                },
            )
        }
    }
    request.reasoningEffort?.let { effort ->
        put(CodexContract.FIELD_REASONING, buildJsonObject { put("effort", effort) })
    }
    put("store", false)
    put("stream", true)
}.toString()

private fun itemJson(item: CodexItem): JsonObject = when (item) {
    is CodexItem.UserText -> buildJsonObject {
        put("role", "user")
        put("content", item.text)
    }
    is CodexItem.AssistantText -> buildJsonObject {
        put("role", "assistant")
        put("content", item.text)
    }
    is CodexItem.FunctionCall -> buildJsonObject {
        put("type", "function_call")
        item.itemId?.let { put("id", it) }
        put("call_id", item.callId)
        put("name", item.name)
        item.namespace?.let { put("namespace", it) }
        put("arguments", item.argumentsJson)
    }
    is CodexItem.FunctionCallOutput -> buildJsonObject {
        put("type", "function_call_output")
        put("call_id", item.callId)
        put("output", item.output)
    }
}

private fun toolJson(tool: CodexTool): JsonObject {
    val schema: JsonElement = try {
        CodexJson.parseToJsonElement(tool.parametersJsonSchema)
    } catch (e: IllegalArgumentException) {
        protocol("schema de ferramenta inválido")
    }
    return buildJsonObject {
        put("type", CodexContract.TOOL_TYPE_FUNCTION)
        put("name", tool.name)
        put("description", tool.description)
        put("parameters", schema)
        put("strict", tool.strict)
    }
}

private fun outputText(response: JsonObject?): String {
    val output = response?.get("output") as? JsonArray ?: return ""
    val builder = StringBuilder()
    for (item in output) {
        val message = item as? JsonObject ?: continue
        if (message.str("type") != "message") continue
        val content = message["content"] as? JsonArray ?: continue
        for (part in content) {
            val p = part as? JsonObject ?: continue
            if (p.str("type") == "output_text") p.str("text")?.let { builder.append(it) }
        }
    }
    return builder.toString()
}

private fun usageOf(response: JsonObject?): CodexUsage? {
    val usage = response?.obj("usage") ?: return null
    return CodexUsage(
        inputTokens = usage.long("input_tokens"),
        outputTokens = usage.long("output_tokens"),
        totalTokens = usage.long("total_tokens"),
    )
}

private fun streamError(obj: JsonObject): CodexError {
    val code = obj.obj("response")?.obj("error")?.str("code") ?: obj.obj("error")?.str("code")
    return mapPlanCode(code, failedStream = true)
}

/** Erros HTTP de chamadas não streaming e de admissão. Só usa códigos conhecidos, nunca o texto do servidor. */
internal fun httpError(status: Int, body: ByteArray, retryAfter: String?): CodexError {
    val code = errorCodeOf(body)
    return when {
        status == 401 -> CodexError.ReauthRequired
        status == 403 -> mapPlanCode(code, failedStream = false)
        status == 429 -> CodexError.UsageLimit(
            retryAfterSec = retryAfter?.trim()?.toLongOrNull(),
            settingsUrl = CodexEndpoints.USAGE_SETTINGS_URL,
        )
        status == 400 -> CodexError.Protocol("pedido recusado pelo serviço")
        status >= 500 -> CodexError.ServiceUnavailable
        else -> CodexError.Protocol("resposta inesperada")
    }
}

private fun mapPlanCode(code: String?, failedStream: Boolean): CodexError = when (code) {
    CodexContract.CODE_USAGE_LIMIT -> CodexError.UsageLimit(null, CodexEndpoints.USAGE_SETTINGS_URL)
    CodexContract.CODE_USAGE_UNAVAILABLE, CodexContract.CODE_USER_UNAVAILABLE -> CodexError.ServiceUnavailable
    CodexContract.CODE_INVALID_USER -> CodexError.ReauthRequired
    CodexContract.CODE_UNSUPPORTED_CAPABILITY -> CodexError.Protocol("pedido não suportado pelo plano")
    in CodexContract.KNOWN_PLAN_CODES -> CodexError.PlanUnavailable(code!!, PLAN_MESSAGE)
    else -> if (failedStream) CodexError.ServiceUnavailable else CodexError.PlanUnavailable("unknown", PLAN_MESSAGE)
}

private const val PLAN_MESSAGE = "Plano ChatGPT indisponível para este pedido."
