package io.github.playertwo1.promptlens.agent.gemini

import io.github.playertwo1.promptlens.agent.AccountRef

/**
 * Conta da API oficial do Gemini (Google AI Studio), uma por chave. A chave não fica aqui.
 * [keySuffix] são os 4 últimos caracteres, só para identificar a conta na tela.
 */
data class GeminiAccount(
    val id: String,
    val keySuffix: String,
) {
    val ref: AccountRef get() = AccountRef(GeminiApiAdapter.PROVIDER_ID, id)

    override fun toString(): String = "GeminiAccount(id=$id)"
}

/** Cofre das chaves da API Gemini. Falha de leitura ou gravação sai como [java.io.IOException], sem a chave. */
interface GeminiKeyVault {
    suspend fun accounts(): List<GeminiAccount>

    suspend fun key(accountId: String): String?

    /** Sal aleatório dos ids de conta. Criado no primeiro uso e mantido depois de desconectar. */
    suspend fun salt(): ByteArray

    suspend fun save(account: GeminiAccount, key: String)

    suspend fun delete(accountId: String)
}
