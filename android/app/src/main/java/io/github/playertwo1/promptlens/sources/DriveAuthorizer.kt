package io.github.playertwo1.promptlens.sources

import android.accounts.Account
import android.content.Context
import android.content.Intent
import android.content.IntentSender
import com.google.android.gms.auth.api.identity.AuthorizationRequest
import com.google.android.gms.auth.api.identity.AuthorizationRequest.ResourceParameter
import com.google.android.gms.auth.api.identity.AuthorizationResult
import com.google.android.gms.auth.api.identity.ClearTokenRequest
import com.google.android.gms.auth.api.identity.Identity
import com.google.android.gms.auth.api.identity.RevokeAccessRequest
import com.google.android.gms.common.api.ApiException
import com.google.android.gms.common.api.CommonStatusCodes
import com.google.android.gms.common.api.Scope
import com.google.android.gms.tasks.Task
import kotlin.coroutines.resume
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.suspendCancellableCoroutine

/** Tela oficial do Google a abrir. Nulo só em teste, onde não há Activity. */
class ConsentPrompt(val sender: IntentSender?)

/** Resposta do Google a um pedido de autorização. */
sealed interface DriveAuth {
    data class Granted(val token: String, val pickedIds: List<String> = emptyList()) : DriveAuth {
        override fun toString(): String = "Granted(token=***, picked=${pickedIds.size})"
    }

    /** Só a pessoa pode autorizar: abra [prompt] ou, na renovação silenciosa, peça para reconectar. */
    data class NeedsUser(val prompt: ConsentPrompt) : DriveAuth
    data object Cancelled : DriveAuth

    /** Este pacote e certificado não têm cliente OAuth registrado no Google Cloud. */
    data object NotConfigured : DriveAuth
    data object Offline : DriveAuth

    /** Google Play Services ausente, antigo ou sem resposta útil. */
    data object Unavailable : DriveAuth
}

interface DriveAuthorizer {
    /**
     * Pede consentimento e abre o seletor oficial. [email] fixa a conta (reconexão); nulo deixa escolher.
     * [fileIds] restringe o seletor aos documentos já vinculados.
     */
    suspend fun pick(email: String?, fileIds: List<String> = emptyList()): DriveAuth

    /** Lê a resposta da tela aberta por [DriveAuth.NeedsUser]. */
    fun finish(data: Intent?): DriveAuth

    /** Token novo sem tela. [DriveAuth.NeedsUser] significa que a permissão não vale mais. */
    suspend fun silent(email: String): DriveAuth

    suspend fun clear(token: String)

    /** Revoga no Google tudo que a conta concedeu ao app. Falso quando o Google não confirmou. */
    suspend fun revoke(email: String): Boolean
}

/** Autorização incremental do Google Identity, só com `drive.file`, e o seletor oficial do Drive. */
class GoogleDriveAuthorizer(context: Context) : DriveAuthorizer {
    private val client = Identity.getAuthorizationClient(context.applicationContext)

    override suspend fun pick(email: String?, fileIds: List<String>): DriveAuth {
        val prompt = AuthorizationRequest.Prompt.CONSENT or
            (if (email == null) AuthorizationRequest.Prompt.SELECT_ACCOUNT else 0)
        val request = request(email)
            .setPrompt(prompt)
            .addResourceParameter(ResourceParameter.PICKER_OAUTH_TRIGGER, "true")
            .addResourceParameter(ResourceParameter.PICKER_ALLOW_MULTIPLE, "true")
            .apply {
                if (fileIds.isNotEmpty()) addResourceParameter(ResourceParameter.PICKER_FILE_IDS, fileIds.joinToString(","))
            }
        return authorize(request.build())
    }

    override fun finish(data: Intent?): DriveAuth {
        if (data == null) return DriveAuth.Cancelled
        return try {
            read(client.getAuthorizationResultFromIntent(data))
        } catch (failure: ApiException) {
            failure.toAuth()
        }
    }

    override suspend fun silent(email: String): DriveAuth = authorize(request(email).build())

    override suspend fun clear(token: String) {
        client.clearToken(ClearTokenRequest.builder().setToken(token).build()).await()
    }

    override suspend fun revoke(email: String): Boolean {
        val request = RevokeAccessRequest.builder().setAccount(Account(email, GOOGLE)).setScopes(SCOPES).build()
        return client.revokeAccess(request).await().isSuccess
    }

    private fun request(email: String?): AuthorizationRequest.Builder = AuthorizationRequest.builder()
        .setRequestedScopes(SCOPES)
        .setOptOutIncludingGrantedScopes(true)
        .apply { if (email != null) setAccount(Account(email, GOOGLE)) }

    private suspend fun authorize(request: AuthorizationRequest): DriveAuth = client.authorize(request).await().fold(
        onSuccess = ::read,
        onFailure = { (it as? ApiException)?.toAuth() ?: DriveAuth.Unavailable },
    )

    private fun read(result: AuthorizationResult): DriveAuth {
        if (result.hasResolution()) {
            return DriveAuth.NeedsUser(ConsentPrompt(result.pendingIntent?.intentSender ?: return DriveAuth.Unavailable))
        }
        val token = result.accessToken?.takeIf { it.isNotBlank() } ?: return DriveAuth.Unavailable
        return DriveAuth.Granted(token, pickedIds(result.tokenResponseParams?.getString(PICKED_IDS)))
    }

    private fun ApiException.toAuth(): DriveAuth = when (statusCode) {
        CommonStatusCodes.CANCELED -> DriveAuth.Cancelled
        CommonStatusCodes.DEVELOPER_ERROR -> DriveAuth.NotConfigured
        CommonStatusCodes.NETWORK_ERROR, CommonStatusCodes.TIMEOUT -> DriveAuth.Offline
        else -> DriveAuth.Unavailable
    }

    private suspend fun <T> Task<T>.await(): Result<T> = suspendCancellableCoroutine { continuation ->
        addOnCompleteListener { task ->
            continuation.resume(
                when {
                    task.isCanceled -> Result.failure(CancellationException("tarefa cancelada"))
                    task.isSuccessful -> Result.success(task.result)
                    else -> Result.failure(task.exception ?: IllegalStateException("sem resposta do Google"))
                },
            )
        }
    }

    companion object {
        private const val GOOGLE = "com.google"
        private const val PICKED_IDS = "picked_file_ids"
        private val SCOPES = listOf(Scope("https://www.googleapis.com/auth/drive.file"))

        internal fun pickedIds(raw: String?): List<String> =
            raw.orEmpty().split(',').map { it.trim() }.filter(DriveClient::isValidFileId).distinct()
    }
}
