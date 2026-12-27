package io.github.playertwo1.promptlens.sources

import android.content.Intent
import io.github.playertwo1.promptlens.agent.VaultKeys
import io.github.playertwo1.promptlens.github.GitHubAccountStore
import io.github.playertwo1.promptlens.github.GitHubProjectCache
import io.github.playertwo1.promptlens.github.GitHubRepository
import io.github.playertwo1.promptlens.github.InMemoryGitHubTokenStorage
import io.github.playertwo1.promptlens.github.OkHttpGitHubApiClient
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.Dispatcher
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.security.ProviderException
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey

/** Jornada do GitHub como fonte contra um servidor HTTP local. Rede, cliente, cofre lógico e vínculos são os de produção. */
class GitHubSourcesTest {
    /** Um repositório com branches, árvores e blobs, e uma conta por token. */
    private class FakeGitHub : Dispatcher() {
        val users = ConcurrentHashMap(mapOf("t-equipe" to (7L to "equipe-atlas"), "t-outra" to (8L to "outra")))
        val heads = ConcurrentHashMap(mapOf("main" to C1))
        val trees = ConcurrentHashMap<String, String>()
        val blobs = ConcurrentHashMap<String, String>()
        val requests = CopyOnWriteArrayList<String>()
        var fullName = "atlas/mobile"
        var failure: MockResponse? = null
        var hold: CountDownLatch? = null
        val reached = CountDownLatch(1)
        var holdRepos: CountDownLatch? = null
        val reposReached = CountDownLatch(1)

        override fun dispatch(request: RecordedRequest): MockResponse {
            val url = request.requestUrl!!
            val path = url.encodedPath
            requests += "${request.method} $path"
            if (path == "/login/device/code") {
                return MockResponse().setBody("""{"device_code":"d","user_code":"ABCD-1234","verification_uri":"https://github.com/login/device","expires_in":900,"interval":1}""")
            }
            if (path == "/login/oauth/access_token") return MockResponse().setBody("""{"access_token":"t-equipe"}""")
            val (id, login) = users[request.getHeader("Authorization").orEmpty().removePrefix("Bearer ")]
                ?: return MockResponse().setResponseCode(401)
            failure?.let { return it }
            if (path == "/user") return MockResponse().setBody("""{"id":$id,"login":"$login"}""").addHeader("X-OAuth-Scopes", "repo")
            if (path == "/user/repos") {
                if (holdRepos != null) {
                    reposReached.countDown()
                    holdRepos?.await(5, TimeUnit.SECONDS)
                    holdRepos = null
                    return MockResponse().setResponseCode(401)
                }
                val page = url.queryParameter("page") ?: "1"
                val response = MockResponse().setBody("[${if (page == "1") repo(42, fullName) else repo(43, "atlas/api")}]")
                return if (page == "1") response.addHeader("Link", "<$url&page=2>; rel=\"next\"") else response
            }
            if (id != 7L) return MockResponse().setResponseCode(404)
            val rest = path.removePrefix("/repositories/42")
            return when {
                rest == path -> MockResponse().setResponseCode(404)
                rest.isEmpty() -> MockResponse().setBody(repo(42, fullName))
                rest == "/branches" -> MockResponse().setBody(heads.keys.joinToString(",", "[", "]") { """{"name":"$it"}""" })
                rest.startsWith("/git/ref/heads/") -> heads[rest.removePrefix("/git/ref/heads/")]
                    ?.let { MockResponse().setBody("""{"object":{"sha":"$it"}}""") }
                rest.startsWith("/git/trees/") -> trees[rest.removePrefix("/git/trees/")]?.let { MockResponse().setBody(it) }
                rest.startsWith("/git/blobs/") -> {
                    reached.countDown()
                    hold?.await(5, TimeUnit.SECONDS)
                    blobs[rest.removePrefix("/git/blobs/")]?.let { MockResponse().setBody(it) }
                }
                else -> null
            } ?: MockResponse().setResponseCode(404)
        }

        private fun repo(id: Long, name: String) = """{"id":$id,"full_name":"$name","name":"x","owner":{"login":"atlas"},"default_branch":"main","private":true,"language":"Kotlin","permissions":{"pull":true}}"""
    }

    private class MemoryAccounts : GitHubSourceAccounts {
        private val list = CopyOnWriteArrayList<GitHubSourceAccount>()
        override suspend fun all(): List<GitHubSourceAccount> = list.toList()
        override suspend fun save(account: GitHubSourceAccount) {
            list.removeAll { it.id == account.id }
            list += account
        }
        override suspend fun remove(id: String) {
            list.removeAll { it.id == id }
        }
    }

    private object NoGoogle : DriveAuthorizer {
        override suspend fun pick(email: String?, fileIds: List<String>): DriveAuth = DriveAuth.Cancelled
        override fun finish(data: Intent?): DriveAuth = DriveAuth.Cancelled
        override suspend fun silent(email: String): DriveAuth = DriveAuth.Cancelled
        override suspend fun clear(token: String) = Unit
        override suspend fun revoke(email: String): Boolean = true
    }

    private object NoDriveAccounts : DriveAccounts {
        override suspend fun all(): List<DriveAccount> = emptyList()
        override suspend fun save(account: DriveAccount) = Unit
        override suspend fun remove(id: String) = Unit
    }

    private val cipher = object : SourceCipher {
        override fun seal(plain: ByteArray) = plain.map { (it.toInt() xor 0x5A).toByte() }.toByteArray()
        override fun open(sealed: ByteArray) = seal(sealed)
    }

    private val hub = FakeGitHub()
    private val storage = InMemoryGitHubTokenStorage()
    private val accounts = MemoryAccounts()
    private val blocked = CopyOnWriteArrayList<String>()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private lateinit var server: MockWebServer
    private lateinit var dir: File
    private lateinit var sources: ProjectSources
    private lateinit var linker: GitHubLinker

    @Before
    fun setUp() {
        dir = Files.createTempDirectory("github-sources-").toFile()
        server = MockWebServer().apply {
            dispatcher = hub
            start()
        }
        hub.trees[C1] = tree("README.md" to B1, "src" to T1, ".env" to B2)
        hub.trees[T1] = tree("Main.kt" to B2, "logo.dat" to B3)
        hub.blobs[B1] = "# Atlas\n\nLeia primeiro."
        hub.blobs[B2] = "fun main() {}"
        hub.blobs[B3] = "a\u0000b"
        open()
    }

    @After
    fun tearDown() {
        scope.cancel()
        runCatching { server.shutdown() }
        dir.deleteRecursively()
    }

    /** Instâncias novas sobre os mesmos arquivos e cofres equivalem a reabrir o aplicativo. */
    private fun open() {
        val base = server.url("/").toString().trimEnd('/')
        val github = GitHubRepository(
            accountStore = GitHubAccountStore(storage),
            api = OkHttpGitHubApiClient(apiBaseUrl = base, oauthBaseUrl = base),
            cache = GitHubProjectCache(File(dir, "antigo")),
            oauthClientId = "Iv1.teste",
            delayMillis = {},
        )
        val access = GitHubAccess({ github }, accounts) { token -> GitHubSourceClient(token, baseUrl = base) }
        sources = ProjectSources(
            scope = scope,
            store = SourceStore(File(dir, "sources.json")),
            cache = SourceCache(File(dir, "cache"), cipher),
            accounts = NoDriveAccounts,
            authorizer = NoGoogle,
            driveClient = { token -> DriveClient(token, baseUrl = base) },
            github = access,
            onBlocked = { blocked += it },
        )
        linker = GitHubLinker(scope, access, sources)
    }

    private suspend fun settled(check: (GitHubLinkState) -> Boolean = { true }): GitHubLinkState = withTimeout(10_000) { linker.state.first { !it.loading && check(it) } }

    private suspend fun link(projectId: String, vararg paths: String): List<SourceRef> {
        linker.open(projectId)
        if (linker.state.value.step == GitHubStep.SignIn) linker.useToken("t-equipe")
        val repos = settled { it.repos.isNotEmpty() }
        linker.select(repos.repos.first())
        settled { it.commit != null }
        linker.chooseFiles()
        settled { it.entries.isNotEmpty() }
        paths.forEach { path ->
            if ('/' in path) {
                linker.openFolder(linker.state.value.entries.first { it.path == path.substringBefore('/') })
                settled { it.location.size == 2 }
            }
            linker.toggle(path)
        }
        linker.link()
        settled { it.step == GitHubStep.Closed }
        return sources.state.value.sources.filter { it.projectId == projectId }
    }

    @Test
    fun deviceFlowShowsTheCodeAndLinksFilesOfAFixedRevision() = runBlocking {
        linker.open("atlas")
        assertEquals(GitHubStep.SignIn, linker.state.value.step)
        linker.signIn()
        val repos = settled { it.repos.isNotEmpty() }
        assertEquals("equipe-atlas", repos.account?.login)
        assertTrue(repos.account!!.canWrite)
        assertTrue(repos.moreRepos)
        linker.loadMoreRepositories()
        assertEquals(listOf("atlas/mobile", "atlas/api"), settled { it.repos.size == 2 }.repos.map { it.fullName })
        assertFalse(linker.state.value.moreRepos)
        linker.search("API")
        assertEquals(1, linker.state.value.visibleRepos.size)

        val linked = link("atlas", "README.md", "src/Main.kt")
        assertEquals(setOf("README.md", "src/Main.kt"), linked.map { it.path }.toSet())
        assertTrue(linked.all { it.revision == C1 && it.itemId == "42" && it.container == "atlas/mobile" && it.branch == "main" })
        assertEquals("# Atlas\n\nLeia primeiro.", sources.read(linked.first { it.path == "README.md" }).content)
        // Dois arquivos do mesmo repositório não dividem a cópia local.
        assertEquals("fun main() {}", sources.read(linked.first { it.path == "src/Main.kt" }).content)
        assertTrue("só leitura", hub.requests.filter { "/login/" !in it }.all { it.startsWith("GET ") })
    }

    @Test
    fun reopeningKeepsTheRevisionUntilTheUpdateIsApproved() = runBlocking {
        val before = link("atlas", "README.md").single()
        hub.heads["main"] = C2
        hub.trees[C2] = tree("README.md" to B4)
        hub.blobs[B4] = "# Atlas\n\nMudou."
        hub.fullName = "atlas/app"
        open()

        val read = sources.read(before)
        assertEquals("# Atlas\n\nLeia primeiro.", read.content)
        assertEquals(C1, read.source.revision)
        assertEquals("atlas/app", read.source.container)

        val update = sources.findUpdate(before) as SourceUpdate.Available
        assertEquals(C2 to "# Atlas\n\nMudou.", update.commit to update.text)
        assertEquals(C1, sources.state.value.sources.single().revision)
        assertTrue(sources.approveUpdate(sources.state.value.sources.single(), update.commit))
        val after = sources.state.value.sources.single()
        assertEquals("# Atlas\n\nMudou.", sources.read(after).content)
        assertEquals(SourceUpdate.Current, sources.findUpdate(after))

        hub.trees[C1.reversed()] = tree("OUTRO.md" to B1)
        hub.heads["main"] = C1.reversed()
        assertEquals(SourceUpdate.FileGone(C1.reversed()), sources.findUpdate(after))
        hub.heads.clear()
        assertEquals(SourceUpdate.BranchGone, sources.findUpdate(after))
        // A branch sumiu, mas a revisão fixada continua legível.
        assertEquals(SourceState.Ok, sources.read(after).state)
    }

    @Test
    fun protectedBinaryAndLinkedEntriesAreNotRead() = runBlocking {
        val client = GitHubSourceClient({ "t-equipe" }, baseUrl = server.url("/").toString())
        hub.trees[C1] = """{"tree":[
            {"path":".env","mode":"100644","type":"blob","sha":"$B2","size":3},
            {"path":"atalho.txt","mode":"120000","type":"blob","sha":"$B1","size":3},
            {"path":"modulo","mode":"160000","type":"commit","sha":"$C2"},
            {"path":"src","mode":"040000","type":"tree","sha":"$T1"}],"truncated":true}"""
        val folder = (client.folder(42, C1) as RemoteResult.Ok).value
        assertTrue(folder.truncated)
        assertEquals(
            mapOf("src" to GitHubEntry.Kind.Folder, ".env" to GitHubEntry.Kind.Protected, "atalho.txt" to GitHubEntry.Kind.Other, "modulo" to GitHubEntry.Kind.Other),
            folder.entries.associate { it.path to it.kind },
        )
        fun failure(path: String) = runBlocking { (client.file(42, path, C1) as RemoteResult.Failure).state }
        assertEquals(SourceState.Unsupported, failure(".env"))
        assertEquals(SourceState.Unsupported, failure("atalho.txt"))
        assertEquals(SourceState.Unsupported, failure("src/logo.dat"))
        assertEquals(SourceState.Unsupported, failure("../segredo"))
        // Lista cortada: não dá para afirmar que o arquivo não existe.
        assertEquals(SourceState.TooLarge, failure("nao-listado.md"))
        assertEquals(SourceState.Removed, failure("src/nao-existe.kt"))
        val long = GitHubSourceClient({ "t-equipe" }, baseUrl = server.url("/").toString(), maxBytes = 8)
        hub.trees[C1] = tree("README.md" to B1)
        assertEquals("# Atlas", (long.file(42, "README.md", C1) as RemoteResult.Ok).value.text.trim())
    }

    @Test
    fun leavingTheAccountDuringADownloadDiscardsTheLateAnswer() = runBlocking {
        val source = link("atlas", "README.md").single()
        val gate = CountDownLatch(1)
        hub.hold = gate
        val read = async(Dispatchers.IO) { sources.read(source) }
        assertTrue(hub.reached.await(5, TimeUnit.SECONDS))
        assertTrue(linker.disconnect(accounts.all().single()))
        gate.countDown()
        val late = withTimeout(10_000) { read.await() }
        assertNull(late.content)
        assertTrue(late.discarded)
        assertNull(storage.loadToken("id:7"))
        assertEquals(listOf(source.id), blocked.toList())
        assertTrue(File(dir, "cache").walkTopDown().none { it.isFile })
        assertEquals(SourceCheck.Blocked, sources.check(listOf(SourceAttachmentId(source.id, false, "n").encode())))
        assertEquals(1, sources.state.value.sources.size)
    }

    @Test
    fun changingAccountKeepsTheFirstOneAndItsLinks() = runBlocking {
        val source = link("atlas", "README.md").single()
        linker.open("atlas")
        settled { it.repos.isNotEmpty() }
        linker.changeAccount()
        linker.useToken("t-outra")
        settled { it.account?.login == "outra" && it.repos.isNotEmpty() }
        assertEquals(setOf("equipe-atlas", "outra"), accounts.all().map { it.login }.toSet())
        assertEquals(SourceState.Ok, sources.read(source).state)
        // Desistir de um login novo não derruba quem já estava conectado.
        linker.changeAccount()
        linker.cancelSignIn()
        assertEquals("t-equipe", storage.loadToken("id:7"))
    }

    @Test
    fun failuresAreToldApartAndNeverRetriedInALoop() = runBlocking {
        val source = link("atlas", "README.md").single()
        val id = SourceAttachmentId(source.id, false, "n").encode()
        suspend fun with(response: MockResponse): SourceState {
            hub.failure = response
            hub.requests.clear()
            return sources.read(source).state.also { assertEquals(1, hub.requests.size) }
        }
        assertEquals(SourceState.RateLimited(30), with(MockResponse().setResponseCode(429).addHeader("Retry-After", "30")))
        assertEquals(SourceCheck.Unconfirmed, sources.check(listOf(id)))
        assertEquals(SourceState.RateLimited(null), with(MockResponse().setResponseCode(403).setBody("""{"message":"You have exceeded a secondary rate limit"}""")))
        assertEquals(SourceState.Failed(500), with(MockResponse().setResponseCode(500)))
        assertTrue(blocked.isEmpty())
        assertEquals(SourceState.NoAccess, with(MockResponse().setResponseCode(403).setBody("""{"message":"Resource protected by organization SAML enforcement"}""")))
        assertEquals(listOf(source.id), blocked.toList())

        hub.failure = MockResponse().setResponseCode(500)
        linker.open("atlas")
        val failed = settled { it.failure != null }
        assertEquals(GitHubFailure.Unexpected, failed.failure)
        assertTrue(failed.repos.isEmpty())
        hub.failure = null
        hub.users.clear()
        assertEquals(SourceState.ReauthRequired, sources.read(source).state)
    }

    @Test
    fun aRecycledLoginNeverLendsItsTokenToTheOldAccount() = runBlocking {
        val source = link("atlas", "README.md").single()
        // A conta 7 mudou de nome e a 8 ficou com o login antigo dela.
        hub.users["t-outra"] = 8L to "equipe-atlas"
        linker.open("atlas")
        settled { it.repos.isNotEmpty() }
        linker.changeAccount()
        linker.useToken("t-outra")
        settled { it.account?.id == "8" && it.repos.isNotEmpty() }
        assertEquals("t-equipe" to "t-outra", storage.loadToken("id:7") to storage.loadToken("id:8"))
        assertEquals(SourceState.Ok, sources.read(source).state)
    }

    @Test
    fun aRejectedTokenEndsEveryFileOfTheAccount() = runBlocking {
        val linked = link("atlas", "README.md", "src/Main.kt")
        linked.forEach { sources.read(it) }
        hub.users.clear()
        assertEquals(SourceState.ReauthRequired, sources.read(linked.first()).state)
        assertEquals(linked.map { it.id }.toSet(), blocked.toSet())
        assertTrue(File(dir, "cache").walkTopDown().none { it.isFile })
        server.shutdown()
        val other = SourceAttachmentId(linked.last().id, staleAccepted = true, nonce = "n").encode()
        assertEquals(SourceCheck.Blocked, sources.check(listOf(other)))
    }

    @Test
    fun aFileOutOfReachInItsRevisionBlocksTheSend() = runBlocking {
        val source = link("atlas", "README.md").single()
        sources.read(source)
        hub.trees.remove(C1)
        assertEquals(SourceCheck.Blocked, sources.check(listOf(SourceAttachmentId(source.id, false, "n").encode())))
        assertEquals(SourceState.Removed, sources.read(source).state)
    }

    @Test
    fun aNewRevisionOnlyEntersThroughTheComparison() = runBlocking {
        val before = link("atlas", "README.md").single()
        sources.read(before)
        hub.heads["main"] = C2
        hub.trees[C2] = tree("README.md" to B4)
        hub.blobs[B4] = "# Atlas\n\nMudou."
        linker.open("atlas")
        linker.select(settled { it.repos.isNotEmpty() }.repos.first())
        settled { it.commit == C2 }
        linker.chooseFiles()
        settled { it.entries.isNotEmpty() }
        linker.toggle("README.md")
        linker.link()
        assertEquals(setOf("README.md"), settled { it.failure == GitHubFailure.OtherRevision }.selected)
        assertEquals(C1, sources.state.value.sources.single().revision)

        assertTrue(sources.approveUpdate(before, C2))
        // Comparação e leitura começadas na revisão anterior não desfazem a aprovação.
        assertFalse(sources.approveUpdate(before, C1))
        assertTrue(sources.read(before).discarded || sources.state.value.sources.single().revision == C2)
        assertEquals(C2, sources.state.value.sources.single().revision)
        // Sem rede, a cópia da revisão antiga não aparece no lugar da aprovada.
        val approved = sources.state.value.sources.single()
        server.shutdown()
        val offline = sources.read(approved, allowStale = true)
        assertNull(offline.content)
        assertEquals(SourceState.Offline(copiaDe = null), offline.state)
    }

    @Test
    fun unlinkIsLocalOnly() = runBlocking {
        val source = link("atlas", "README.md").single()
        sources.read(source)
        hub.requests.clear()
        assertTrue(sources.unlink(source))
        assertTrue(sources.state.value.sources.isEmpty())
        assertTrue(hub.requests.isEmpty())
    }

    @Test
    fun staleRejectedFailureInLinkerAfterReSignInDoesNotRevokeRestoredAccount() = runBlocking {
        val source = link("atlas", "README.md").single()
        assertEquals("# Atlas\n\nLeia primeiro.", sources.read(source).content)

        val gate = CountDownLatch(1)
        hub.holdRepos = gate
        linker.open("atlas")
        assertTrue(hub.reposReached.await(5, TimeUnit.SECONDS))

        // Account is restored (re-signed in) while the previous repositories() request is still in-flight
        sources.accountRestored(source.account)
        gate.countDown()

        val failed = settled { it.failure == GitHubFailure.Rejected }
        assertEquals(GitHubFailure.Rejected, failed.failure)
        assertTrue(blocked.isEmpty())
        assertNull(sources.health.value[source.id])
        assertTrue(File(dir, "cache").walkTopDown().any { it.isFile })
        assertEquals(SourceState.Ok, sources.read(source).state)
    }

    @Test
    fun keystoreGitHubAccountsCachesReadsUpdatesImmediatelyAndRetriesAfterIoError() = runBlocking {
        val vaultDir = File(dir, "gh-vault").apply { mkdirs() }
        val keys = CountingKeys()
        val first = GitHubSourceAccount("7", "equipe-atlas", listOf("repo"))
        val second = GitHubSourceAccount("8", "outra", listOf("read:user"))
        val third = GitHubSourceAccount("9", "falhou", emptyList())

        KeystoreGitHubSourceAccounts(vaultDir, keys).save(first)
        val reopened = KeystoreGitHubSourceAccounts(vaultDir, keys)
        keys.resetCounts()

        assertEquals(listOf(first), reopened.all())
        assertEquals(listOf(first), reopened.all())
        assertEquals(listOf(first), reopened.all())
        assertEquals(1, keys.findCalls)

        reopened.save(second)
        assertEquals(listOf(first, second), reopened.all())
        assertEquals(1, keys.findCalls)

        keys.failCreate = ProviderException("keystore indisponível")
        var writeFailed = false
        try {
            reopened.save(third)
        } catch (_: IOException) {
            writeFailed = true
        }
        assertTrue(writeFailed)
        keys.failCreate = null
        assertEquals(listOf(first, second), reopened.all())

        reopened.remove(first.id)
        assertEquals(listOf(second), reopened.all())
        assertEquals(1, keys.findCalls)

        val retryStore = KeystoreGitHubSourceAccounts(vaultDir, keys)
        keys.failFind = ProviderException("keystore fora")
        var readFailed = false
        try {
            retryStore.all()
        } catch (_: IOException) {
            readFailed = true
        }
        assertTrue(readFailed)

        keys.failFind = null
        keys.resetCounts()
        assertEquals(listOf(second), retryStore.all())
        assertEquals(listOf(second), retryStore.all())
        assertEquals(1, keys.findCalls)
    }

    @Test
    fun sharedOkHttpClientReusesConnectionsAcrossGitHubSourceClients() = runBlocking {
        val localServer = MockWebServer().apply { start() }
        val sharedClient = OkHttpClient()
        try {
            val repoJson = """{"id":42,"full_name":"atlas/mobile","default_branch":"main","private":true,"permissions":{"pull":true}}"""
            localServer.enqueue(MockResponse().setBody(repoJson))
            localServer.enqueue(MockResponse().setBody(repoJson))
            val base = localServer.url("/").toString().trimEnd('/')

            val firstClient = GitHubSourceClient({ "t-equipe" }, client = sharedClient, baseUrl = base)
            val secondClient = GitHubSourceClient({ "t-equipe" }, client = sharedClient, baseUrl = base)

            assertTrue(firstClient.repository(42) is RemoteResult.Ok)
            assertTrue(secondClient.repository(42) is RemoteResult.Ok)

            val firstReq = localServer.takeRequest(5, TimeUnit.SECONDS)!!
            val secondReq = localServer.takeRequest(5, TimeUnit.SECONDS)!!
            assertEquals(0, firstReq.sequenceNumber)
            assertTrue("expected pooled connection reuse", secondReq.sequenceNumber > 0)
        } finally {
            sharedClient.dispatcher.executorService.shutdown()
            sharedClient.connectionPool.evictAll()
            localServer.shutdown()
        }
    }

    private class CountingKeys : VaultKeys {
        private var key: SecretKey? = null
        private val findCount = AtomicInteger(0)
        var failFind: Throwable? = null
        var failCreate: Throwable? = null

        val findCalls: Int get() = findCount.get()

        fun resetCounts() {
            findCount.set(0)
        }

        override fun find(): SecretKey? {
            failFind?.let { throw it }
            findCount.incrementAndGet()
            return key
        }

        override fun findOrCreate(): SecretKey {
            failCreate?.let { throw it }
            return key ?: KeyGenerator.getInstance("AES").apply { init(256) }.generateKey().also { key = it }
        }
    }

    @Test
    fun staleRejectedFailureInLinkerAfterReSignInDoesNotRevokeRestoredAccount() = runBlocking {
        val source = link("atlas", "README.md").single()
        assertEquals("# Atlas\n\nLeia primeiro.", sources.read(source).content)

        val gate = CountDownLatch(1)
        hub.holdRepos = gate
        linker.open("atlas")
        assertTrue(hub.reposReached.await(5, TimeUnit.SECONDS))

        // Account is restored (re-signed in) while the previous repositories() request is still in-flight
        sources.accountRestored(source.account)
        gate.countDown()

        val failed = settled { it.failure == GitHubFailure.Rejected }
        assertEquals(GitHubFailure.Rejected, failed.failure)
        assertTrue(blocked.isEmpty())
        assertNull(sources.health.value[source.id])
        assertTrue(File(dir, "cache").walkTopDown().any { it.isFile })
        assertEquals(SourceState.Ok, sources.read(source).state)
    }

    private companion object {
        val C1 = "c1".repeat(20)
        val C2 = "c2".repeat(20)
        val T1 = "a1".repeat(20)
        val B1 = "b1".repeat(20)
        val B2 = "b2".repeat(20)
        val B3 = "b3".repeat(20)
        val B4 = "b4".repeat(20)

        fun tree(vararg items: Pair<String, String>) = items.joinToString(",", """{"truncated":false,"tree":[""", "]}") { (name, sha) ->
            val folder = sha == T1
            """{"path":"$name","mode":"${if (folder) "040000" else "100644"}","type":"${if (folder) "tree" else "blob"}","sha":"$sha","size":10}"""
        }
    }
}
