package io.github.playertwo1.promptlens.github

import android.content.Context

/**
 * Links diretos oficiais do GitHub para criação de token pessoal e OAuth App.
 */
object GitHubAuthLinks {
    const val FINE_GRAINED_PAT_URL = "https://github.com/settings/personal-access-tokens/new"
    const val OAUTH_APP_URL = "https://github.com/settings/applications/new"
}

/**
 * Normaliza o Client ID removendo espaços nas pontas.
 */
fun normalizeOAuthClientId(raw: String?): String = raw?.trim().orEmpty()

/**
 * Valida se um Client ID é não vazio e não contém espaços internos.
 */
fun isValidOAuthClientId(raw: String?): Boolean {
    val normalized = normalizeOAuthClientId(raw)
    return normalized.isNotEmpty() && normalized.none(Char::isWhitespace)
}

/**
 * Resolve o Client ID efetivo do Device Flow:
 * prioriza o valor salvo pelo usuário quando válido; caso contrário usa o de BuildConfig.
 */
fun resolveOAuthClientId(savedClientId: String?, buildConfigClientId: String): String {
    val saved = normalizeOAuthClientId(savedClientId)
    if (saved.isNotEmpty() && saved.none(Char::isWhitespace)) return saved
    val fallback = normalizeOAuthClientId(buildConfigClientId)
    return if (fallback.isNotEmpty() && fallback.none(Char::isWhitespace)) fallback else ""
}

/**
 * Persistência local do Client ID OAuth personalizado (Device Flow).
 */
interface GitHubOAuthClientIdStore {
    fun load(): String?
    fun save(clientId: String)
    fun clear()
}

/**
 * Implementação em memória para testes JVM e defaults seguros.
 */
class InMemoryGitHubOAuthClientIdStore(initial: String? = null) : GitHubOAuthClientIdStore {
    private var stored: String? = initial?.let(::normalizeOAuthClientId)?.takeIf { it.isNotEmpty() }

    override fun load(): String? = stored

    override fun save(clientId: String) {
        val normalized = normalizeOAuthClientId(clientId)
        stored = normalized.takeIf { it.isNotEmpty() }
    }

    override fun clear() {
        stored = null
    }
}

/**
 * Persistência local em SharedPreferences privados do app, sem logar o valor.
 */
class PrefsGitHubOAuthClientIdStore(
    context: Context,
) : GitHubOAuthClientIdStore {
    private val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    override fun load(): String? = prefs.getString(KEY_OAUTH_CLIENT_ID, null)
        ?.let(::normalizeOAuthClientId)
        ?.takeIf { it.isNotEmpty() }

    override fun save(clientId: String) {
        val normalized = normalizeOAuthClientId(clientId)
        if (normalized.isEmpty()) {
            clear()
        } else {
            prefs.edit().putString(KEY_OAUTH_CLIENT_ID, normalized).apply()
        }
    }

    override fun clear() {
        prefs.edit().remove(KEY_OAUTH_CLIENT_ID).apply()
    }

    private companion object {
        const val PREFS_NAME = "promptlens_github_oauth"
        const val KEY_OAUTH_CLIENT_ID = "oauth_client_id"
    }
}
