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
 * Resumo de uma conta no cofre Claude, sem expor tokens.
 */
data class ClaudeAccountSnapshot(
    val account: ClaudeAccount,
    val hasTokens: Boolean,
)

/**
 * Conta e tokens Claude lidos em conjunto do cofre.
 */
data class ClaudeAccountEntry(
    val account: ClaudeAccount,
    val tokens: ClaudeTokens?,
)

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

    /** Contas conhecidas e presença de tokens, lidas em uma única operação quando suportado. */
    suspend fun accountSnapshots(): List<ClaudeAccountSnapshot> =
        loadAll().map { (account, tokens) -> ClaudeAccountSnapshot(account = account, hasTokens = tokens != null) }

    /** Conta e tokens juntos em uma única leitura quando suportado. */
    suspend fun loadEntry(accountId: String): ClaudeAccountEntry? {
        val account = accounts().firstOrNull { it.id == accountId }
        val tokens = load(accountId)
        if (account == null && tokens == null) return null
        return ClaudeAccountEntry(account = account ?: ClaudeAccount(id = accountId), tokens = tokens)
    }
}
