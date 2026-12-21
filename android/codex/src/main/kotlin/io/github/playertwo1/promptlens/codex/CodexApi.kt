package io.github.playertwo1.promptlens.codex

/** Relógio injetável. Produção usa [SYSTEM]; testes usam um relógio controlado. */
fun interface CodexClock {
    fun nowMs(): Long

    companion object {
        val SYSTEM: CodexClock = CodexClock { System.currentTimeMillis() }
    }
}

/** Conta registrada. `id` é um hash estável de issuer, sub e workspace; não contém tokens. */
data class CodexAccount(
    val id: String,
    val clientId: String,
    val displayName: String?,
    val email: String?,
)

/** Tokens da sessão. `toString` é redigido e nunca deve entrar em log ou mensagem. */
class CodexTokens(
    val access: String,
    val refresh: String,
    val idToken: String?,
    val expiresAtEpochMs: Long,
) {
    override fun toString(): String = "CodexTokens(redacted)"
}

/** Resumo de uma conta no cofre Codex, sem expor tokens. */
data class CodexAccountSnapshot(
    val account: CodexAccount,
    val hasTokens: Boolean,
)

/** Conta e tokens Codex lidos em conjunto do cofre. */
data class CodexAccountEntry(
    val account: CodexAccount,
    val tokens: CodexTokens?,
)

/**
 * Armazenamento seguro fornecido pelo app. O cliente grava o refresh novo antes de usá-lo;
 * o app é responsável pelo armazenamento criptografado e pelas permissões do arquivo ou chave.
 */
interface CodexVault {
    suspend fun load(accountId: String): CodexTokens?
    suspend fun save(account: CodexAccount, tokens: CodexTokens)
    /** Apaga só os tokens. A conta e o client_id salvo continuam, para reautenticação. */
    suspend fun clearTokens(accountId: String)

    /** Apaga a conta inteira, inclusive o client_id. */
    suspend fun remove(accountId: String)

    /** Contas conhecidas, com ou sem tokens. */
    suspend fun accounts(): List<CodexAccount>

    /** Contas conhecidas e presença de tokens, lidas em uma única operação quando suportado. */
    suspend fun accountSnapshots(): List<CodexAccountSnapshot> =
        accounts().map { CodexAccountSnapshot(account = it, hasTokens = load(it.id) != null) }

    /** Conta e tokens juntos em uma única leitura quando suportado. */
    suspend fun loadEntry(accountId: String): CodexAccountEntry? {
        val account = accounts().firstOrNull { it.id == accountId } ?: return null
        return CodexAccountEntry(account = account, tokens = load(accountId))
    }

    /** Identificador estável do host (urn:uuid:, urn:ietf:params:oauth:jwk-thumbprint: ou did:key:). */
    suspend fun hostId(): String
}

data class CodexModel(val slug: String, val displayName: String)

sealed interface CodexItem {
    data class UserText(val text: String) : CodexItem {
        override fun toString(): String = "UserText(redacted)"
    }

    data class AssistantText(val text: String) : CodexItem {
        override fun toString(): String = "AssistantText(redacted)"
    }

    /**
     * Chamada de função. [namespace] e [itemId] vêm do servidor quando presentes e são reenviados no histórico.
     * NAO_CONFIRMADO: a documentação não diz como a resposta identifica o namespace.
     */
    data class FunctionCall(
        val callId: String,
        val name: String,
        val argumentsJson: String,
        val namespace: String? = null,
        val itemId: String? = null,
    ) : CodexItem {
        override fun toString(): String = "FunctionCall(callId=$callId, name=$name, redacted)"
    }

    data class FunctionCallOutput(val callId: String, val output: String) : CodexItem {
        override fun toString(): String = "FunctionCallOutput(callId=$callId, redacted)"
    }
}

/**
 * Ferramenta de função dentro do namespace do request. [parametersJsonSchema] é um objeto JSON de schema.
 * [strict] é enviado como true: a documentação recomenda strict; o suporte a strict dentro de namespace é NAO_CONFIRMADO.
 */
data class CodexTool(
    val name: String,
    val description: String,
    val parametersJsonSchema: String,
    val strict: Boolean = true,
) {
    override fun toString(): String = "CodexTool(name=$name)"
}

data class CodexRequest(
    val model: String,
    val instructions: String,
    val input: List<CodexItem>,
    val tools: List<CodexTool> = emptyList(),
    val reasoningEffort: String? = null,
    /** Todas as ferramentas vão dentro de um namespace de nível superior (documentado em Defining namespaces). */
    val toolNamespace: String = "promptlens",
) {
    override fun toString(): String =
        "CodexRequest(model=$model, items=${input.size}, tools=${tools.size}, redacted)"
}

data class CodexUsage(val inputTokens: Long?, val outputTokens: Long?, val totalTokens: Long?)

sealed interface CodexEvent {
    data class Started(val responseId: String) : CodexEvent
    data class TextDelta(val text: String) : CodexEvent
    data class ToolCall(val call: CodexItem.FunctionCall) : CodexEvent
    data class Completed(val text: String, val usage: CodexUsage?) : CodexEvent
    data class Failed(val error: CodexError) : CodexEvent
}

sealed interface CodexError {
    data object NotSignedIn : CodexError
    data object ReauthRequired : CodexError

    /** [code] vem de uma lista fixa de códigos conhecidos; [message] é texto fixo, nunca do servidor. */
    data class PlanUnavailable(val code: String, val message: String) : CodexError
    data class UsageLimit(val retryAfterSec: Long?, val settingsUrl: String) : CodexError
    data object ServiceUnavailable : CodexError

    /** [outcomeUnknown] = true quando o pedido pode ter sido processado. */
    data class Network(val outcomeUnknown: Boolean) : CodexError
    data class Protocol(val message: String) : CodexError
}

sealed interface SignInResult {
    data class Success(val account: CodexAccount) : SignInResult
    data object Cancelled : SignInResult
    data object TimedOut : SignInResult
    data class Failed(val reason: CodexError) : SignInResult
}

sealed interface SignOutResult {
    data object Revoked : SignOutResult

    /** Tokens locais foram apagados, mas a revogação remota não foi confirmada. */
    data class LocalOnly(val remoteError: CodexError) : SignOutResult
}

/** Lançada apenas por [CodexClient.models]; a mensagem nunca contém dados do servidor. */
class CodexException internal constructor(val error: CodexError) :
    Exception("CodexException(${error::class.simpleName})")
