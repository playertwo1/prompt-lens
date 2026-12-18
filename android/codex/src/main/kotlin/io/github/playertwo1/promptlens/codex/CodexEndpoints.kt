package io.github.playertwo1.promptlens.codex

/**
 * Endpoints do OpenAI. O padrão é produção. Só o construtor aceita outros valores.
 * [allowInsecureForTests] libera URLs HTTP locais e existe apenas para testes; nunca use em produção.
 */
data class CodexEndpoints(
    val authorize: String = PRODUCTION_AUTHORIZE,
    val token: String = PRODUCTION_TOKEN,
    val revocation: String = PRODUCTION_REVOCATION,
    val jwks: String = PRODUCTION_JWKS,
    val issuer: String = PRODUCTION_ISSUER,
    val apiBase: String = PRODUCTION_API_BASE,
    val allowInsecureForTests: Boolean = false,
) {
    init {
        if (!allowInsecureForTests) {
            listOf(authorize, token, revocation, jwks, apiBase).forEach {
                require(it.startsWith("https://")) { "endpoint sem HTTPS fora de teste" }
            }
        }
    }

    companion object {
        // Fonte: https://auth.openai.com/.well-known/openid-configuration (valores literais)
        const val PRODUCTION_AUTHORIZE = "https://auth.openai.com/api/accounts/authorize"
        const val PRODUCTION_TOKEN = "https://auth.openai.com/api/accounts/oauth/token"
        const val PRODUCTION_REVOCATION = "https://auth.openai.com/api/accounts/oauth/revoke"
        const val PRODUCTION_JWKS = "https://auth.openai.com/.well-known/jwks.json"
        const val PRODUCTION_ISSUER = "https://auth.openai.com"

        // Fonte: https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference
        const val PRODUCTION_API_BASE = "https://api.openai.com/v1"

        // Fonte: https://developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery
        const val USAGE_SETTINGS_URL = "https://chatgpt.com/settings/usage"
    }
}
