package io.github.playertwo1.promptlens.agent

import org.junit.Test

class AccountResolutionTest {
    private val ready = account("a", AccountStatus.Ready)
    private val other = account("b", AccountStatus.Ready)

    private fun account(id: String, status: AccountStatus) = AgentAccount(
        ref = AccountRef("provedor", id),
        displayName = "Conta $id",
        detail = null,
        capabilities = setOf(Capability.Conversation),
        status = status,
    )

    @Test
    fun withoutSavedChoiceTheFirstReadyAccountIsUsed() {
        val resolved = resolveAccount(FunctionChoice(null, null), listOf(account("x", AccountStatus.ReauthRequired), ready), emptySet())
        assertEquals(ready.ref, (resolved as AccountResolution.Ready).account.ref)
    }

    @Test
    fun withoutSavedChoiceAPausedAccountIsSkipped() {
        val resolved = resolveAccount(FunctionChoice(null, null), listOf(ready, other), paused = setOf(ready.ref))
        assertEquals(other.ref, (resolved as AccountResolution.Ready).account.ref)
    }

    @Test
    fun withoutSavedChoiceAndNoReadyAccountThereIsNone() {
        val resolved = resolveAccount(FunctionChoice(null, null), listOf(account("x", AccountStatus.ReauthRequired)), emptySet())
        assertEquals(AccountResolution.None, resolved)
    }

    @Test
    fun savedAccountThatIsPausedIsNeverReplacedByAnotherReadyAccount() {
        val resolved = resolveAccount(FunctionChoice(ready.ref, null), listOf(ready, other), paused = setOf(ready.ref))
        assertEquals(AccountResolution.Unavailable(ready.ref, ready.displayName, ChosenUnavailableReason.Paused), resolved)
    }

    @Test
    fun savedAccountThatIsGoneIsReportedAsDisconnectedNotReplaced() {
        val gone = AccountRef("provedor", "sumiu")
        val resolved = resolveAccount(FunctionChoice(gone, null), listOf(ready), emptySet())
        assertEquals(AccountResolution.Unavailable(gone, null, ChosenUnavailableReason.Disconnected), resolved)
    }

    @Test
    fun savedAccountThatNeedsReauthIsReported() {
        val stale = account("a", AccountStatus.ReauthRequired)
        val resolved = resolveAccount(FunctionChoice(stale.ref, null), listOf(stale, other), emptySet())
        assertEquals(AccountResolution.Unavailable(stale.ref, stale.displayName, ChosenUnavailableReason.ReauthRequired), resolved)
    }

    @Test
    fun savedAccountWithOtherStatusIsUnavailable() {
        val broken = account("a", AccountStatus.Unavailable("rede"))
        val resolved = resolveAccount(FunctionChoice(broken.ref, null), listOf(broken), emptySet())
        assertEquals(AccountResolution.Unavailable(broken.ref, broken.displayName, ChosenUnavailableReason.Unavailable), resolved)
    }

    @Test
    fun savedReadyAccountIsUsedEvenWhenAnotherComesFirst() {
        val resolved = resolveAccount(FunctionChoice(other.ref, null), listOf(ready, other), emptySet())
        assertEquals(other.ref, (resolved as AccountResolution.Ready).account.ref)
    }
}
