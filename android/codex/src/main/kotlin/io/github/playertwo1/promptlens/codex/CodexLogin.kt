package io.github.playertwo1.promptlens.codex

import java.io.IOException
import java.net.ConnectException
import java.net.UnknownHostException
import okhttp3.FormBody
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient

/**
 * Login "Sign in with ChatGPT" (token sharing para apps open source) com PKCE S256,
 * state e nonce novos por tentativa e callback em 127.0.0.1.
 */
class CodexLogin(
    private val endpoints: CodexEndpoints = CodexEndpoints(),
    private val vault: CodexVault,
    http: OkHttpClient,
    private val clock: CodexClock = CodexClock.SYSTEM,
) {
    private val transport = CodexTransport(endpoints, http)
    private val verifier = IdTokenVerifier(transport, endpoints, clock)

    /**
     * Abre o navegador com [openBrowser], espera o callback e troca o código.
     * [reauthAccountId] reusa o client_id salvo da conta (reautenticação), sem novo registro.
     */
    suspend fun signIn(
        openBrowser: (String) -> Unit,
        timeoutMs: Long = 170_000,
        reauthAccountId: String? = null,
    ): SignInResult {
        val hostId = vault.hostId()
        if (CodexContract.HOST_ID_PREFIXES.none { hostId.startsWith(it) }) {
            return SignInResult.Failed(CodexError.Protocol("host id inválido"))
        }
        val priorAccount: CodexAccount? = reauthAccountId?.let { id ->
            vault.accounts().firstOrNull { it.id == id }
                ?: return SignInResult.Failed(CodexError.NotSignedIn)
        }
        val priorTokens = reauthAccountId?.let { vault.load(it) }
        val codeVerifier = Crypto.randomBase64Url(48)
        val challenge = Crypto.base64Url(Crypto.sha256(codeVerifier))
        val state = Crypto.randomBase64Url(32)
        val nonce = Crypto.randomBase64Url(32)
        val clientIdForAuth = priorAccount?.clientId ?: CodexContract.DYNAMIC_CLIENT_ID

        return LoopbackListener(state).use { listener ->
            val url = authorizeUrl(
                clientId = clientIdForAuth,
                redirectUri = listener.redirectUri,
                state = state,
                nonce = nonce,
                challenge = challenge,
                hostId = hostId,
                reauth = priorAccount != null,
                loginHint = priorAccount?.email,
                idTokenHint = priorTokens?.idToken,
            )
            try {
                openBrowser(url)
            } catch (e: RuntimeException) {
                return SignInResult.Failed(CodexError.Protocol("navegador indisponível"))
            }
            when (val callback = listener.await(timeoutMs)) {
                null -> SignInResult.TimedOut
                CallbackResult.Denied -> SignInResult.Cancelled
                CallbackResult.Failed -> SignInResult.Failed(CodexError.ServiceUnavailable)
                is CallbackResult.Authorized -> completeSignIn(
                    callback = callback,
                    priorAccount = priorAccount,
                    codeVerifier = codeVerifier,
                    redirectUri = listener.redirectUri,
                    nonce = nonce,
                )
            }
        }
    }

    private suspend fun completeSignIn(
        callback: CallbackResult.Authorized,
        priorAccount: CodexAccount?,
        codeVerifier: String,
        redirectUri: String,
        nonce: String,
    ): SignInResult {
        val clientId = if (priorAccount != null) {
            val issued = callback.issuedClientId
            if (issued != null && issued != priorAccount.clientId) {
                return SignInResult.Failed(CodexError.Protocol("client_id divergente na reautenticação"))
            }
            priorAccount.clientId
        } else {
            val issued = callback.issuedClientId?.takeIf {
                it.isNotEmpty() && it != CodexContract.DYNAMIC_CLIENT_ID
            } ?: return SignInResult.Failed(CodexError.Protocol("registro incompleto"))
            issued
        }
        return try {
            val form = FormBody.Builder()
                .add("grant_type", "authorization_code")
                .add("client_id", clientId)
                .add("code", callback.code)
                .add("code_verifier", codeVerifier)
                .add("redirect_uri", redirectUri)
                .add("resource", endpoints.apiBase)
                .build()
            val tokenCall = transport.postToken(form)
            val json = when (tokenCall) {
                is TokenCall.Ok -> tokenCall.json
                is TokenCall.Rejected -> protocol("troca de código recusada")
                is TokenCall.ServerError -> return SignInResult.Failed(CodexError.ServiceUnavailable)
            }
            val access = json.str("access_token") ?: protocol("resposta de token sem access_token")
            val refresh = json.str("refresh_token") ?: protocol("resposta de token sem refresh_token")
            val idToken = json.str("id_token") ?: protocol("resposta de token sem id_token")
            val expiresIn = json.long("expires_in")?.takeIf { it > 0 } ?: protocol("resposta de token sem expires_in")
            json.str("scope")?.let { granted ->
                val grantedSet = granted.split(' ').toSet()
                if (!grantedSet.containsAll(CodexContract.SCOPES.split(' '))) {
                    protocol("escopos insuficientes concedidos")
                }
            }
            val claims = verifier.verify(idToken, clientId, nonce)
            val accountId = accountIdFor(claims.issuer, claims.subject)
            // Reautenticação: o login precisa ser da mesma pessoa/workspace da conta. Nada é gravado se não for.
            if (priorAccount != null && accountId != priorAccount.id) {
                protocol("identidade diferente da conta reautenticada")
            }
            val account = CodexAccount(
                id = accountId,
                clientId = clientId,
                displayName = claims.name,
                email = claims.email,
            )
            val tokens = CodexTokens(
                access = access,
                refresh = refresh,
                idToken = idToken,
                expiresAtEpochMs = clock.nowMs() + expiresIn * 1000,
            )
            vault.save(account, tokens)
            SignInResult.Success(account)
        } catch (e: CodexException) {
            SignInResult.Failed(e.error)
        } catch (e: IOException) {
            // O código pode ter sido consumido; não é seguro dizer que nada aconteceu.
            SignInResult.Failed(CodexError.Network(outcomeUnknown = true))
        }
    }

    private fun authorizeUrl(
        clientId: String,
        redirectUri: String,
        state: String,
        nonce: String,
        challenge: String,
        hostId: String,
        reauth: Boolean,
        loginHint: String?,
        idTokenHint: String?,
    ): String {
        val builder = endpoints.authorize.toHttpUrl().newBuilder()
            .addQueryParameter("client_id", clientId)
            .addQueryParameter("redirect_uri", redirectUri)
            .addQueryParameter("response_type", "code")
            .addQueryParameter("scope", CodexContract.SCOPES)
            .addQueryParameter("state", state)
            .addQueryParameter("nonce", nonce)
            .addQueryParameter("code_challenge", challenge)
            .addQueryParameter("code_challenge_method", "S256")
            .addQueryParameter("ext_agent_host_id", hostId)
            .addQueryParameter("resource", endpoints.apiBase)
        if (reauth) {
            loginHint?.let { builder.addQueryParameter("login_hint", it) }
            idTokenHint?.let { builder.addQueryParameter("id_token_hint", it) }
        } else {
            builder.addQueryParameter("agent_name_hint", CodexContract.AGENT_NAME_HINT)
        }
        return builder.build().toString()
    }

    private fun accountIdFor(issuer: String, subject: String): String =
        Crypto.sha256Hex("$issuer\n$subject\n${CodexContract.WORKSPACE_CLAIM_VALUE}")
}

/** Indica se a exceção é de rede antes do envio (seguro de repetir) ou de envio desconhecido. */
internal fun ioOutcomeUnknown(e: IOException): Boolean = !(e is ConnectException || e is UnknownHostException)
