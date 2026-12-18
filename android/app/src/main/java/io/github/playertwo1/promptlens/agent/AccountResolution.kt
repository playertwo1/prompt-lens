package io.github.playertwo1.promptlens.agent

/** Motivo pelo qual a conta escolhida não pode receber pedidos agora. */
enum class ChosenUnavailableReason { Paused, Disconnected, ReauthRequired, Unavailable }

/** Resultado de escolher a conta de uma função (Conversa ou Melhorar). */
sealed interface AccountResolution {
    data class Ready(val account: AgentAccount) : AccountResolution

    /** Havia escolha salva e ela não pode ser usada. Nunca vira outra conta em silêncio. */
    data class Unavailable(val ref: AccountRef, val name: String?, val reason: ChosenUnavailableReason) : AccountResolution

    /** Sem escolha salva e nenhuma conta pronta. */
    data object None : AccountResolution
}

/**
 * Regra única de escolha de conta, usada por Conversa, Melhorar e pelo envio ao agente. Com escolha salva,
 * só essa conta serve: pausada, desconectada ou pedindo reautenticação vira [AccountResolution.Unavailable].
 * Sem escolha salva, usa a primeira conta pronta e não pausada.
 */
fun resolveAccount(choice: FunctionChoice, accounts: List<AgentAccount>, paused: Set<AccountRef>): AccountResolution {
    val saved = choice.account
    if (saved == null) {
        val first = accounts.firstOrNull { it.status == AccountStatus.Ready && it.ref !in paused }
        return first?.let { AccountResolution.Ready(it) } ?: AccountResolution.None
    }
    val account = accounts.firstOrNull { it.ref == saved }
        ?: return AccountResolution.Unavailable(saved, null, ChosenUnavailableReason.Disconnected)
    val reason = when {
        saved in paused -> ChosenUnavailableReason.Paused
        account.status == AccountStatus.ReauthRequired -> ChosenUnavailableReason.ReauthRequired
        account.status != AccountStatus.Ready -> ChosenUnavailableReason.Unavailable
        else -> return AccountResolution.Ready(account)
    }
    return AccountResolution.Unavailable(saved, account.displayName, reason)
}
