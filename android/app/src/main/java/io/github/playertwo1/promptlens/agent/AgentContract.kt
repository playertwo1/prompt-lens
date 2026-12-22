package io.github.playertwo1.promptlens.agent

import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.StateFlow

/**
 * Contrato independente de provedor. Nenhum tipo aqui conhece HTTP, OAuth ou o formato de um provedor:
 * cada adaptador (simulado em debug, Codex em A5, ...) traduz o seu protocolo para estes tipos.
 */
enum class Capability { Login, Improve, Conversation, AttachText, AttachImage, Tools, Resume, Cancel }

enum class AgentFunction { Improve, Agent }

/** Identidade de uma conta dentro de um provedor. Não carrega token. */
data class AccountRef(
    val providerId: String,
    val accountId: String,
    val organizationId: String? = null,
)

sealed interface AccountStatus {
    data object Ready : AccountStatus
    data object ReauthRequired : AccountStatus
    data object Paused : AccountStatus
    data class Unavailable(val reason: String) : AccountStatus
}

data class AgentAccount(
    val ref: AccountRef,
    val displayName: String,
    val detail: String?,
    val capabilities: Set<Capability>,
    val status: AccountStatus,
)

/** Modelo oferecido pelo provedor. [id] é o identificador original, enviado sem alteração. */
data class AgentModel(val id: String, val name: String)

enum class AgentRole { User, Assistant }

/** Turno do histórico enviado ao adaptador. Só turnos concluídos entram no histórico. */
data class AgentMessage(val role: AgentRole, val text: String)

/**
 * Pedido ao adaptador. O texto do usuário já chega mascarado (core redactSecretsDetailed).
 * [system] é nulo na conversa e preenchido pela melhoria.
 */
data class AgentRequest(
    val requestId: String,
    val sessionId: String,
    val account: AccountRef,
    val model: String,
    val system: String?,
    val history: List<AgentMessage>,
    val effort: String?,
)

sealed interface AgentEvent {
    data object Started : AgentEvent
    data class Delta(val text: String) : AgentEvent
    /** Ação que exige aprovação. Nesta versão a conversa não executa ferramentas: vira falha. */
    data class ApprovalRequired(val summary: String) : AgentEvent
    data class Completed(val text: String) : AgentEvent
    data class Failed(val failure: AgentFailure) : AgentEvent
}

sealed interface AgentFailure {
    data object ReauthRequired : AgentFailure
    data class Forbidden(val message: String) : AgentFailure
    data class UsageLimit(val retryAfterSec: Long?, val url: String?) : AgentFailure
    data object Offline : AgentFailure
    /** Envio feito, resposta não confirmada: o estado é Incerta e só um toque explícito reenvia. */
    data object OutcomeUnknown : AgentFailure
    data object ServiceUnavailable : AgentFailure

    /** O modelo escolhido não está mais no catálogo da conta. Nunca há substituto automático. */
    data object ModelUnavailable : AgentFailure

    /** O modelo recusou responder. */
    data object Refused : AgentFailure

    /** A resposta parou no limite de saída: o texto recebido está incompleto. */
    data object OutputLimit : AgentFailure

    /** O pedido passou do tamanho aceito pelo provedor. */
    data object RequestTooLarge : AgentFailure
    data object Unexpected : AgentFailure

    /** O pedido não pôde ser gravado no aparelho antes do envio. Nada foi enviado. */
    data object StorageUnavailable : AgentFailure

    /** Não há navegador que aceite a URL de login. O login falha na hora, sem esperar. */
    data object BrowserUnavailable : AgentFailure

    /** O navegador não devolveu o retorno de login dentro do prazo. */
    data object LoginTimedOut : AgentFailure
}

sealed interface ConnectResult {
    data class Connected(val account: AgentAccount) : ConnectResult
    data object Cancelled : ConnectResult
    data class Failed(val failure: AgentFailure) : ConnectResult
}

sealed interface DisconnectResult {
    data object Disconnected : DisconnectResult
    /** Tokens apagados neste aparelho; a revogação no provedor não foi confirmada. */
    data object LocalOnly : DisconnectResult
    data object NotConnected : DisconnectResult
}

interface AgentAdapter {
    val providerId: String
    val displayName: String

    /** Contas conectadas agora. Uma conta desconectada sai desta lista. */
    val accounts: StateFlow<List<AgentAccount>>

    /** Carrega contas guardadas de execuções anteriores. Chamado uma vez na inicialização do processo. */
    suspend fun restoreAccounts() = Unit

    /**
     * Fluxo de login. [openBrowser] recebe uma URL https já montada pelo adaptador; se não houver navegador
     * ele lança [LoginBrowserUnavailable], e o adaptador não deve engolir essa exceção.
     * [reauth] é a conta a reautenticar (mesmo identificador); nulo para conta nova.
     */
    suspend fun connect(reauth: AccountRef? = null, openBrowser: (String) -> Unit): ConnectResult

    suspend fun disconnect(ref: AccountRef): DisconnectResult

    /** Lista de modelos. Falha de rede ou do provedor lança [ModelsUnavailableException]. */
    suspend fun models(ref: AccountRef): List<AgentModel>

    /**
     * Envia um pedido. Cancelar o Flow cancela o pedido. Um Flow termina depois de Completed ou Failed;
     * eventos após o primeiro terminal são descartados pelo consumidor.
     */
    fun send(request: AgentRequest): Flow<AgentEvent>

    /** Testa a conexão da conta sem enviar prompt pago. */
    suspend fun testConnection(ref: AccountRef): AccountTestResult {
        val account = accounts.value.firstOrNull { it.ref == ref }
            ?: return AccountTestResult.Failed("Conta não encontrada")
        return when (val status = account.status) {
            AccountStatus.Ready -> AccountTestResult.Ok("Conexão ativa")
            AccountStatus.Paused -> AccountTestResult.Failed("Conta pausada")
            AccountStatus.ReauthRequired -> AccountTestResult.Failed("Reautenticação necessária")
            is AccountStatus.Unavailable -> AccountTestResult.Failed(status.reason)
        }
    }

    /** Consulta cota oficial da conta quando suportado pelo provedor. */
    suspend fun fetchQuota(ref: AccountRef): QuotaFetchResult = QuotaFetchResult.Unavailable

    /** Opções de esforço suportadas para o modelo e função. Lista vazia oculta o controle. */
    fun supportedEfforts(ref: AccountRef, modelId: String, function: AgentFunction): List<String> = emptyList()
}

sealed interface AccountTestResult {
    data class Ok(val message: String) : AccountTestResult
    data class Failed(val reason: String) : AccountTestResult
}

enum class QuotaUnit { Percent, Tokens, Requests, Credits }

enum class QuotaReadingSource { Official, LocalEstimate }

data class QuotaWindow(
    val id: String,
    val label: String,
    val unit: QuotaUnit,
    val limit: Double?,
    val remaining: Double?,
    val resetsAtEpochMs: Long? = null,
    val sharedScope: String? = null,
)

data class AccountQuotaSnapshot(
    val ref: AccountRef,
    val windows: List<QuotaWindow>,
    val source: QuotaReadingSource,
    val fetchedAtEpochMs: Long,
    val isStale: Boolean = false,
    val error: String? = null,
    val localUsageCount: Int = 0,
    val localTokensEstimate: Long = 0L,
)

sealed interface QuotaFetchResult {
    data class Available(val snapshot: AccountQuotaSnapshot) : QuotaFetchResult
    data object Unavailable : QuotaFetchResult
    data class Failed(val reason: String) : QuotaFetchResult
}

/** Provedor listado em Contas sem adaptador nesta versão. [reason] é curto e vem da matriz de compatibilidade. */
data class UnavailableProvider(val providerId: String, val displayName: String, val reason: String)

/** Lançada pelo [AgentAdapter.models] quando a lista não pode ser obtida. Nunca carrega dados do provedor. */
class ModelsUnavailableException(val failure: AgentFailure) : RuntimeException("Modelos indisponíveis: ${failure::class.simpleName}")

/** Lançada pelo openBrowser de [AgentAdapter.connect] quando o navegador não abre a URL. */
class LoginBrowserUnavailable : RuntimeException("Navegador indisponível para o login")

/** Resultado de [loadModels]: a lista, ou a falha que a tela mostra com "Tentar de novo". */
sealed interface ModelsResult {
    data class Loaded(val models: List<AgentModel>) : ModelsResult
    data class Failed(val failure: AgentFailure) : ModelsResult

    /** Só com a lista do provedor em mãos: sem rede, com falha ou vazia, nada é dado como retirado. */
    fun confirmsRetired(modelId: String): Boolean =
        this is Loaded && models.isNotEmpty() && models.none { it.id == modelId }
}

/** Carrega os modelos sem deixar a exceção escapar. Cancelamento é repassado. */
suspend fun loadModels(adapter: AgentAdapter, ref: AccountRef): ModelsResult = try {
    ModelsResult.Loaded(adapter.models(ref))
} catch (cancelled: kotlin.coroutines.cancellation.CancellationException) {
    throw cancelled
} catch (unavailable: ModelsUnavailableException) {
    ModelsResult.Failed(unavailable.failure)
} catch (other: Exception) {
    ModelsResult.Failed(AgentFailure.Unexpected)
}
