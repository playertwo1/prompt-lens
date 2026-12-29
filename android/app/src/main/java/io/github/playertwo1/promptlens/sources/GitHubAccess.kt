package io.github.playertwo1.promptlens.sources

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AndroidVaultKeys
import io.github.playertwo1.promptlens.agent.KeystoreBlobStore
import io.github.playertwo1.promptlens.agent.VaultKeys
import io.github.playertwo1.promptlens.agent.decodeVaultAccounts
import io.github.playertwo1.promptlens.agent.encodeVaultAccounts
import io.github.playertwo1.promptlens.agent.str
import io.github.playertwo1.promptlens.github.GitHubAccount
import io.github.playertwo1.promptlens.github.GitHubDeviceCodePrompt
import io.github.playertwo1.promptlens.github.GitHubError
import io.github.playertwo1.promptlens.github.GitHubRepository
import io.github.playertwo1.promptlens.github.gitHubVaultKey
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.StateFlow
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.io.File
import java.io.IOException

/** Conta do GitHub usada como fonte. O token fica no cofre do módulo GitHub, na chave do [id]. */
data class GitHubSourceAccount(val id: String, val login: String, val scopes: List<String> = emptyList()) {
    val ref: AccountRef get() = AccountRef(PROVIDER_ID, id)
    internal val vaultKey: String get() = gitHubVaultKey(id)

    /** O OAuth clássico só lê repositórios privados com `repo`, que também escreve. */
    val canWrite: Boolean get() = "repo" in scopes || "public_repo" in scopes

    companion object {
        const val PROVIDER_ID = "github"
    }
}

interface GitHubSourceAccounts {
    suspend fun all(): List<GitHubSourceAccount>
    suspend fun save(account: GitHubSourceAccount)
    suspend fun remove(id: String)
}

/** Contas do GitHub em arquivo cifrado pelo Android Keystore, fora do backup. A última usada fica no fim. */
class KeystoreGitHubSourceAccounts internal constructor(
    dir: File,
    keys: VaultKeys,
    dispatcher: CoroutineDispatcher = Dispatchers.IO,
) : GitHubSourceAccounts {
    constructor(dir: File) : this(dir, AndroidVaultKeys("promptlens_github_accounts_v1"))

    private val blob = KeystoreBlobStore<List<GitHubSourceAccount>>(
        file = File(dir, "github_accounts.bin"),
        keys = keys,
        aad = "promptlens.github.accounts|v1",
        label = "cofre de contas do GitHub",
        encode = { list ->
            encodeVaultAccounts(list) { account ->
                buildJsonObject {
                    put("id", account.id)
                    put("login", account.login)
                    put("scopes", account.scopes.joinToString(" "))
                }
            }
        },
        decode = { text ->
            decodeVaultAccounts(text) {
                GitHubSourceAccount(it.str("id"), it.str("login"), it.str("scopes").split(' ').filter(String::isNotEmpty))
            }
        },
        dispatcher = dispatcher,
        cacheInMemory = true,
    )

    override suspend fun all(): List<GitHubSourceAccount> = blob.read().orEmpty()

    override suspend fun save(account: GitHubSourceAccount) = blob.update { current -> current.orEmpty().filterNot { it.id == account.id } + account }

    override suspend fun remove(id: String) = blob.updateIfPresent { current -> current.filterNot { it.id == id } }
}

/** Contas e tokens do GitHub para as fontes, sobre o login já existente no módulo GitHub. */
class GitHubAccess(
    private val github: () -> GitHubRepository,
    private val accounts: GitHubSourceAccounts,
    private val clientFor: (token: suspend () -> String?) -> GitHubSourceClient = { GitHubSourceClient(it) },
) {
    val isDeviceFlowConfigured: Boolean get() = github().isDeviceFlowConfigured

    val customOAuthClientId: StateFlow<String> get() = github().customOAuthClientId

    val hasBuildDefaultClientId: Boolean get() = github().oauthClientId.isNotBlank()

    fun saveCustomOAuthClientId(rawClientId: String): Boolean = github().saveCustomOAuthClientId(rawClientId)

    fun clearCustomOAuthClientId() = github().clearCustomOAuthClientId()

    suspend fun all(): List<GitHubSourceAccount> = accounts.all()

    fun client(account: AccountRef): GitHubSourceClient = clientFor {
        accounts.all().firstOrNull { it.ref == account }?.let { github().accountStore.tokenFor(it.vaultKey) }
    }

    /** Fluxo de dispositivo oficial. [onPrompt] mostra o código que a pessoa digita no GitHub. */
    suspend fun signIn(onPrompt: (GitHubDeviceCodePrompt) -> Unit): GitHubSourceAccount = remember(github().signInWithDeviceFlow(onPromptReady = onPrompt))

    /** Token criado pela pessoa no GitHub. Vai direto para o cofre. */
    suspend fun useToken(token: String): GitHubSourceAccount = remember(github().connectWithPersonalToken(token))

    fun cancelSignIn() = github().cancelDeviceFlow()

    suspend fun select(account: GitHubSourceAccount) = accounts.save(account)

    /** Apaga o token e a conta deste aparelho. */
    suspend fun forget(account: GitHubSourceAccount) {
        github().accountStore.forget(account.vaultKey)
        accounts.remove(account.id)
    }

    private suspend fun remember(user: GitHubAccount): GitHubSourceAccount {
        val id = user.id ?: throw GitHubError.PolicyViolation("GitHub account without id")
        val account = GitHubSourceAccount(id.toString(), user.login, user.scopes)
        try {
            accounts.save(account)
        } catch (e: IOException) {
            // Sem o registro da conta, o token ficaria órfão no cofre.
            github().accountStore.forget(account.vaultKey)
            throw e
        }
        return account
    }
}
