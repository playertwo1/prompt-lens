package io.github.playertwo1.promptlens.agent.anthropic

import io.github.playertwo1.promptlens.agent.AccountRef

/**
 * Conta da API oficial da Anthropic, uma por chave. A chave não fica aqui.
 * [keySuffix] são os 4 últimos caracteres, só para o nome na tela.
 */
data class AnthropicAccount(
    val id: String,
    val keySuffix: String,
    val organizationId: String? = null,
) {
    val ref: AccountRef get() = AccountRef(AnthropicApiAdapter.PROVIDER_ID, id, organizationId)

    override fun toString(): String = "AnthropicAccount(id=$id)"
}

/** Cofre das chaves da API. Falha de leitura ou gravação sai como [java.io.IOException], sem a chave. */
interface AnthropicKeyVault {
    suspend fun accounts(): List<AnthropicAccount>

    suspend fun key(accountId: String): String?

    /** Sal aleatório dos ids de conta. Criado no primeiro uso e mantido depois de desconectar. */
    suspend fun salt(): ByteArray

    suspend fun save(account: AnthropicAccount, key: String)

    suspend fun delete(accountId: String)
}
