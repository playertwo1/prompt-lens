package io.github.playertwo1.promptlens.agent.claude

/**
 * Conta Claude autenticada via OAuth.
 * Nenhum e-mail ou dado sensível aparece em [toString].
 */
data class ClaudeAccount(
    val id: String,
    val email: String? = null,
    val displayName: String? = null,
) {
    override fun toString(): String = "ClaudeAccount(id=$id)"
}

/**
 * Tokens OAuth do Claude.
 * Nenhum token aparece em [toString].
 */
data class ClaudeTokens(
    val accessToken: String,
    val refreshToken: String,
    val expiresAtMs: Long,
) {
    override fun toString(): String = "ClaudeTokens(expiresAtMs=$expiresAtMs)"
}

/**
 * Cofre de contas e tokens Claude. Interface testável em memória para testes unitários.
 */
interface ClaudeVault {
    suspend fun accounts(): List<ClaudeAccount>
    suspend fun load(accountId: String): ClaudeTokens?
    suspend fun loadAll(): List<Pair<ClaudeAccount, ClaudeTokens?>> =
        accounts().map { account -> account to load(account.id) }
    suspend fun save(account: ClaudeAccount, tokens: ClaudeTokens)
    suspend fun delete(accountId: String)
}
