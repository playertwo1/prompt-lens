package io.github.playertwo1.promptlens.sources

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.github.GitHubDeviceCodePrompt
import io.github.playertwo1.promptlens.github.GitHubError
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.IOException
import java.util.UUID

enum class GitHubStep { Closed, SignIn, Repositories, Files }

enum class GitHubFailure { NotConfigured, Expired, Denied, Rejected, Offline, RateLimited, NoAccess, NotFound, Empty, OtherRevision, SaveFailed, Unexpected }

/** Pasta aberta na navegação. [sha] é a árvore dela na revisão fixada. */
data class GitHubLocation(val path: String, val sha: String)

/** Etapas para vincular arquivos do GitHub. Vive no processo: girar a tela não perde a escolha. */
data class GitHubLinkState(
    val step: GitHubStep = GitHubStep.Closed,
    val projectId: String = "",
    val account: GitHubSourceAccount? = null,
    val prompt: GitHubDeviceCodePrompt? = null,
    val repos: List<GitHubRepoItem> = emptyList(),
    val moreRepos: Boolean = false,
    val query: String = "",
    val repo: GitHubRepoItem? = null,
    val branch: String? = null,
    val commit: String? = null,
    val branches: List<String> = emptyList(),
    val moreBranches: Boolean = false,
    val location: List<GitHubLocation> = emptyList(),
    val entries: List<GitHubEntry> = emptyList(),
    val truncated: Boolean = false,
    val selected: Set<String> = emptySet(),
    val loading: Boolean = false,
    val failure: GitHubFailure? = null,
) {
    val visibleRepos: List<GitHubRepoItem>
        get() = if (query.isBlank()) repos else repos.filter { it.fullName.contains(query.trim(), ignoreCase = true) }
}

/** Escolha de conta, repositório, branch, revisão e arquivos. Só lê do GitHub e só grava vínculos locais. */
class GitHubLinker(
    private val scope: CoroutineScope,
    private val access: GitHubAccess,
    private val sources: ProjectSources,
    private val newId: () -> String = { UUID.randomUUID().toString() },
    private val clock: () -> Long = { System.currentTimeMillis() },
    private val io: CoroutineDispatcher = Dispatchers.IO,
) {
    private val _state = MutableStateFlow(GitHubLinkState())
    val state: StateFlow<GitHubLinkState> = _state.asStateFlow()

    private val _accounts = MutableStateFlow<List<GitHubSourceAccount>>(emptyList())
    val accounts: StateFlow<List<GitHubSourceAccount>> = _accounts.asStateFlow()

    private var job: Job? = null
    private var repoPage = 1
    private var branchPage = 1

    init {
        scope.launch { reloadAccounts() }
    }

    val canUseBrowser: Boolean get() = access.isDeviceFlowConfigured

    val customOAuthClientId: StateFlow<String> get() = access.customOAuthClientId

    val hasBuildDefaultClientId: Boolean get() = access.hasBuildDefaultClientId

    fun saveCustomOAuthClientId(rawClientId: String): Boolean = access.saveCustomOAuthClientId(rawClientId)

    fun clearCustomOAuthClientId() = access.clearCustomOAuthClientId()

    /** Abre a escolha para um projeto, na última conta usada ou no login. */
    fun open(projectId: String) {
        val account = _accounts.value.lastOrNull()
        if (account == null) {
            run(GitHubLinkState(GitHubStep.SignIn, projectId), loading = false) {}
        } else {
            openRepositories(projectId, account)
        }
    }

    /** Entrar de novo depois que o GitHub encerrou o acesso. Os vínculos da conta voltam a valer com ela. */
    fun signInAgain(projectId: String) = run(GitHubLinkState(GitHubStep.SignIn, projectId), loading = false) {}

    /** Entrar com outra conta. A atual continua conectada e os vínculos dela não mudam. */
    fun changeAccount() = run(GitHubLinkState(GitHubStep.SignIn, _state.value.projectId), loading = false) {}

    fun use(account: GitHubSourceAccount) = run(_state.value.copy(failure = null)) {
        access.select(account)
        reloadAccounts()
        loadRepositories(GitHubLinkState(GitHubStep.Repositories, _state.value.projectId, account))
    }

    fun signIn() = run(_state.value.copy(failure = null)) {
        entered(access.signIn { prompt -> _state.update { it.copy(prompt = prompt) } })
    }

    fun useToken(token: String) = run(_state.value.copy(failure = null)) { entered(access.useToken(token)) }

    fun cancelSignIn() {
        job?.cancel()
        access.cancelSignIn()
        _state.update { it.copy(prompt = null, loading = false, failure = null) }
    }

    fun search(query: String) = _state.update { it.copy(query = query) }

    fun loadMoreRepositories() = run(_state.value.copy(failure = null)) {
        val current = _state.value
        val page = client(current).repositories(repoPage + 1).orFail()
        repoPage++
        _state.update { it.copy(repos = (it.repos + page.items).distinctBy(GitHubRepoItem::id), moreRepos = page.hasMore) }
    }

    fun select(repo: GitHubRepoItem) = run(_state.value.copy(repo = repo, branch = null, commit = null, failure = null)) {
        val commit = client(_state.value).head(repo.id, repo.defaultBranch).orFail()
        _state.update { it.copy(branch = repo.defaultBranch, commit = commit) }
    }

    /** Lista os arquivos da revisão mostrada, sem baixar o conteúdo. */
    fun chooseFiles() {
        val current = _state.value
        val repo = current.repo ?: return
        val commit = current.commit ?: return
        run(current.copy(step = GitHubStep.Files, branches = emptyList(), failure = null).atRoot(commit)) {
            coroutineScope {
                val folder = async { client(current).folder(repo.id, commit).orFail() }
                val branches = async { client(current).branches(repo.id, 1).orFail() }
                branchPage = 1
                val names = branches.await()
                show(folder.await())
                _state.update { it.copy(branches = names.items, moreBranches = names.hasMore) }
            }
        }
    }

    fun loadMoreBranches() = run(_state.value.copy(failure = null)) {
        val repo = _state.value.repo ?: return@run
        val page = client(_state.value).branches(repo.id, branchPage + 1).orFail()
        branchPage++
        _state.update { it.copy(branches = (it.branches + page.items).distinct(), moreBranches = page.hasMore) }
    }

    /** Outra branch é outra revisão: a seleção recomeça. */
    fun selectBranch(name: String) {
        val current = _state.value
        val repo = current.repo ?: return
        run(current.copy(failure = null)) {
            val commit = client(current).head(repo.id, name).orFail()
            val folder = client(current).folder(repo.id, commit).orFail()
            _state.update { it.copy(branch = name).atRoot(commit) }
            show(folder)
        }
    }

    fun openFolder(entry: GitHubEntry) {
        if (entry.kind != GitHubEntry.Kind.Folder) return
        go(_state.value.location + GitHubLocation(entry.path, entry.sha))
    }

    fun toggle(path: String) = _state.update { current ->
        val file = current.entries.firstOrNull { it.path == path && it.kind == GitHubEntry.Kind.File }
        when {
            file == null -> current
            path in current.selected -> current.copy(selected = current.selected - path)
            else -> current.copy(selected = current.selected + path)
        }
    }

    /**
     * Vincula os arquivos marcados na revisão mostrada. Um arquivo já vinculado em outra revisão fica como está e
     * continua marcado: a troca só acontece depois da comparação, em [ProjectSources.approveUpdate].
     */
    fun link() {
        val current = _state.value
        val repo = current.repo ?: return
        val commit = current.commit ?: return
        val account = current.account ?: return
        if (current.selected.isEmpty()) return
        run(current.copy(failure = null)) {
            val linked = sources.state.value.sources.filter {
                it.projectId == current.projectId && it.account == account.ref && it.itemId == repo.id.toString()
            }
            val fixed = linked.filter { it.path in current.selected && it.revision != commit }.mapNotNull { it.path }.toSet()
            val saved = sources.link(
                (current.selected - fixed).sorted().map { path ->
                    val existing = linked.firstOrNull { it.path == path }
                    SourceRef(
                        id = existing?.id ?: newId(),
                        projectId = current.projectId,
                        kind = SourceKind.GitHub,
                        account = account.ref,
                        itemId = repo.id.toString(),
                        name = path.substringAfterLast('/'),
                        path = path,
                        revision = commit,
                        mimeType = "text/plain",
                        linkedAt = existing?.linkedAt ?: clock(),
                        readAt = existing?.readAt,
                        container = repo.fullName,
                        branch = current.branch,
                    )
                },
            )
            _state.update {
                when {
                    !saved -> it.copy(failure = GitHubFailure.SaveFailed)
                    fixed.isNotEmpty() -> it.copy(selected = fixed, failure = GitHubFailure.OtherRevision)
                    else -> GitHubLinkState()
                }
            }
        }
    }

    /** Um passo para trás na escolha. */
    fun back() {
        val current = _state.value
        when {
            current.step == GitHubStep.Files && current.location.size > 1 -> go(current.location.dropLast(1))
            current.step == GitHubStep.Files -> {
                job?.cancel()
                _state.value = current.copy(
                    step = GitHubStep.Repositories,
                    selected = emptySet(),
                    entries = emptyList(),
                    location = emptyList(),
                    loading = false,
                    failure = null,
                )
            }
            else -> close()
        }
    }

    fun close() {
        if (_state.value.step == GitHubStep.SignIn) access.cancelSignIn()
        job?.cancel()
        _state.value = GitHubLinkState()
    }

    /** Tira a conta deste aparelho: token, cópias e trechos em rascunho. Nada muda no GitHub. */
    suspend fun disconnect(account: GitHubSourceAccount): Boolean = withContext(io) {
        close()
        sources.endAccount(account.ref)
        val removed = try {
            access.forget(account)
            true
        } catch (_: IOException) {
            false
        }
        reloadAccounts()
        removed
    }

    private fun openRepositories(projectId: String, account: GitHubSourceAccount) {
        val start = GitHubLinkState(GitHubStep.Repositories, projectId, account)
        run(start) { loadRepositories(start) }
    }

    private suspend fun entered(account: GitHubSourceAccount) {
        sources.accountRestored(account.ref)
        reloadAccounts()
        loadRepositories(GitHubLinkState(GitHubStep.Repositories, _state.value.projectId, account))
    }

    private suspend fun loadRepositories(start: GitHubLinkState) {
        _state.value = start.copy(loading = true)
        repoPage = 1
        val ref = start.account?.ref
        val epoch = ref?.let(sources::epochOf)
        val page = client(start).repositories(1).orFail(ref, epoch)
        _state.update { it.copy(repos = page.items, moreRepos = page.hasMore) }
    }

    private fun go(location: List<GitHubLocation>) {
        val current = _state.value
        val repo = current.repo ?: return
        val target = location.lastOrNull() ?: return
        run(current.copy(failure = null)) {
            val folder = client(current).folder(repo.id, target.sha, target.path).orFail()
            _state.update { it.copy(location = location) }
            show(folder)
        }
    }

    private fun show(folder: GitHubFolder) = _state.update { it.copy(entries = folder.entries, truncated = folder.truncated) }

    private fun GitHubLinkState.atRoot(commit: String) = copy(
        commit = commit,
        location = listOf(GitHubLocation("", commit)),
        entries = emptyList(),
        truncated = false,
        selected = emptySet(),
    )

    private fun client(state: GitHubLinkState): GitHubSourceClient = access.client(state.account?.ref ?: throw Stop(GitHubFailure.NoAccess))

    /** Uma operação por vez: a anterior é cancelada e a resposta tardia dela não altera a tela. */
    private fun run(start: GitHubLinkState, loading: Boolean = true, block: suspend () -> Unit) {
        val previous = job
        previous?.cancel()
        _state.value = start.copy(loading = loading, prompt = null)
        job = scope.launch(io) {
            previous?.join()
            val startAccount = start.account?.ref
            val startEpoch = startAccount?.let(sources::epochOf)
            val failure = try {
                block()
                null
            } catch (stop: Stop) {
                if (stop.failure == GitHubFailure.Rejected) {
                    val ref = stop.account ?: _state.value.account?.ref
                    val expectedEpoch = stop.epoch ?: if (ref == startAccount) startEpoch else null
                    if (ref != null) sources.endAccount(ref, expectedEpoch)
                }
                stop.failure
            } catch (error: GitHubError) {
                error.failure()
            } catch (_: IOException) {
                GitHubFailure.SaveFailed
            }
            _state.update { it.copy(loading = false, prompt = null, failure = failure ?: it.failure) }
        }
    }

    private suspend fun reloadAccounts() {
        try {
            _accounts.value = access.all()
        } catch (_: IOException) {
            // Cofre fora do ar: a lista fica como estava e a próxima leitura tenta de novo.
        }
    }

    private fun <T> RemoteResult<T>.orFail(account: AccountRef? = null, epoch: Long? = null): T = when (this) {
        is RemoteResult.Ok -> value
        is RemoteResult.Failure -> throw Stop(state.failure(), account, epoch)
    }

    private class Stop(
        val failure: GitHubFailure,
        val account: AccountRef? = null,
        val epoch: Long? = null,
    ) : Exception(failure.name)
}

private fun SourceState.failure(): GitHubFailure = when (this) {
    is SourceState.Offline -> GitHubFailure.Offline
    is SourceState.RateLimited -> GitHubFailure.RateLimited
    SourceState.Revoked, SourceState.ReauthRequired -> GitHubFailure.Rejected
    SourceState.NoAccess -> GitHubFailure.NoAccess
    SourceState.Removed -> GitHubFailure.NotFound
    is SourceState.Failed -> when {
        reason == GitHubSourceClient.EMPTY_REPOSITORY -> GitHubFailure.Empty
        isConnection() -> GitHubFailure.Offline
        else -> GitHubFailure.Unexpected
    }
    else -> GitHubFailure.Unexpected
}

private fun GitHubError.failure(): GitHubFailure = when (this) {
    is GitHubError.DeviceFlowExpired -> GitHubFailure.Expired
    is GitHubError.DeviceFlowDenied -> GitHubFailure.Denied
    is GitHubError.AccessRevoked -> GitHubFailure.Rejected
    is GitHubError.RateLimited -> GitHubFailure.RateLimited
    is GitHubError.NetworkTimeout -> GitHubFailure.Offline
    is GitHubError.PolicyViolation -> GitHubFailure.NotConfigured
    else -> GitHubFailure.Unexpected
}
