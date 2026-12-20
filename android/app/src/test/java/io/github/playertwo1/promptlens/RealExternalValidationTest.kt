package io.github.playertwo1.promptlens

import io.github.playertwo1.promptlens.agent.autonomy.AutonomyMode
import io.github.playertwo1.promptlens.github.ExplicitConfirmation
import io.github.playertwo1.promptlens.github.GitHubAccountStore
import io.github.playertwo1.promptlens.github.GitHubActionsService
import io.github.playertwo1.promptlens.github.GitHubCentralService
import io.github.playertwo1.promptlens.github.GitHubMultiAccountStore
import io.github.playertwo1.promptlens.github.GitHubProjectContext
import io.github.playertwo1.promptlens.github.GitHubPublishService
import io.github.playertwo1.promptlens.github.GitHubReleaseService
import io.github.playertwo1.promptlens.github.GitHubReviewService
import io.github.playertwo1.promptlens.github.InMemoryGitHubTokenStorage
import io.github.playertwo1.promptlens.github.OkHttpGitHubApiClient
import io.github.playertwo1.promptlens.mcp.McpCallResult
import io.github.playertwo1.promptlens.mcp.McpConnectionManager
import io.github.playertwo1.promptlens.mcp.McpPermissionDecision
import io.github.playertwo1.promptlens.mcp.McpPermissionGate
import io.github.playertwo1.promptlens.mcp.McpServerEntry
import io.github.playertwo1.promptlens.mcp.McpTransport
import io.github.playertwo1.promptlens.project.FileChange
import io.github.playertwo1.promptlens.project.ProjectChangeset
import io.github.playertwo1.promptlens.project.sha256Hex
import java.net.InetAddress
import javax.net.ssl.SSLContext
import javax.net.ssl.TrustManager
import javax.net.ssl.X509TrustManager
import java.security.cert.X509Certificate
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.Dispatcher
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test

/**
 * Validação externa real (opt-in via PROMPTLENS_REAL_QA=1):
 * 1) GitHub API real (https://api.github.com) em repositório privado descartável.
 * 2) Servidor MCP HTTPS/TLS real temporário via JSON-RPC 2.0 + McpPermissionGate.
 */
class RealExternalValidationTest {

    @Test
    fun realGitHubApiFlowOnDisposableRepo() = runBlocking {
        assumeTrue("Requer PROMPTLENS_REAL_QA=1", System.getenv("PROMPTLENS_REAL_QA") == "1")
        val token = System.getenv("PROMPTLENS_GH_TOKEN").orEmpty()
        assumeTrue("Requer PROMPTLENS_GH_TOKEN", token.isNotBlank())

        val owner = "playertwo1"
        val repo = "promptlens-qa-descartavel"
        val api = OkHttpGitHubApiClient()

        // 1. Autenticação e leitura seletiva real (A8b)
        val account = api.fetchUser(token)
        assertEquals(owner, account.login)

        val branches = api.fetchBranches(token, owner, repo)
        val defaultBranch = branches.first().name
        val headSha = api.fetchBranchHeadSha(token, owner, repo, defaultBranch)
        assertTrue(headSha.length >= 7)

        val readme = api.fetchFileContent(token, owner, repo, "README.md", defaultBranch)
        assertTrue(readme.isNotBlank())

        // 2. Proposta A8a + publicação em branch de trabalho + PR único real (A8b)
        val accountStore = GitHubAccountStore(InMemoryGitHubTokenStorage())
        accountStore.setConnected(account, token, emptyList())
        val publishService = GitHubPublishService(api, accountStore)
        val newContent = "$readme\n\nValidado via PromptLens Android QA real.\n"
        val changeset = ProjectChangeset(
            id = "cs-real-qa",
            projectId = "$owner/$repo",
            sessionId = "sess-real-qa",
            changes = listOf(
                FileChange(
                    relativePath = "README.md",
                    originalContent = readme,
                    originalHash = sha256Hex(readme),
                    newContent = newContent,
                    rationale = "Validacao real A8b/A8d-A8g em repo descartavel",
                ),
            ),
        )
        val ctx = GitHubProjectContext(
            accountLogin = owner,
            owner = owner,
            repo = repo,
            defaultBranch = defaultBranch,
            branch = defaultBranch,
            headSha = headSha,
        )
        val workingBranch = "qa/promptlens-real-a8b"
        val proposal = publishService.prepareProposal(
            context = ctx,
            changeset = changeset,
            workingBranch = workingBranch,
            commitMessage = "test(qa): validacao real A8b em repo descartavel",
        )
        val epoch = accountStore.currentEpoch()
        val publishResult = publishService.publishProposal(
            proposal = proposal,
            approvedPushHash = proposal.pushApprovalBindingHash,
            operationEpoch = epoch,
            force = false,
            createPrTitle = "QA Real A8b: validacao em repo descartavel",
            createPrBody = "PR criado automaticamente pelo teste real de QA do PromptLens.",
            createPrBaseBranch = defaultBranch,
        )
        assertEquals(workingBranch, publishResult.workingBranch)
        assertTrue(publishResult.commitSha.length >= 7)
        val pr = publishResult.pullRequest
        assertNotNull(pr)

        // 3. Issues, Actions, Revisão de PR e Release draft reais (A8d–A8g)
        val multiStore = GitHubMultiAccountStore(InMemoryGitHubTokenStorage())
        multiStore.addOrUpdateAccount(account, token, emptyList(), makeActive = true)
        val central = GitHubCentralService(api, multiStore)
        val issue = central.createIssue(
            login = owner,
            owner = owner,
            repo = repo,
            title = "QA Real A8d: issue descartavel",
            body = "Validacao real da API de issues do GitHub.",
            confirmation = ExplicitConfirmation(confirmed = true),
        )
        assertTrue(issue.number > 0)

        val actions = GitHubActionsService(api, multiStore)
        val runs = actions.listWorkflowRunsForSha(owner, owner, repo, headSha = publishResult.commitSha)
        assertNotNull(runs)

        val review = GitHubReviewService(api, multiStore)
        val prDetail = review.getPullRequestDetail(owner, owner, repo, pr!!.number)
        assertEquals(pr.number, prDetail.number)

        val releases = GitHubReleaseService(api, multiStore)
        val draftRelease = releases.createRelease(
            login = owner,
            owner = owner,
            repo = repo,
            tagName = "v0.0.1-qa-real",
            targetCommitish = publishResult.commitSha,
            name = "QA Real A8g Draft",
            body = "Rascunho gerado pelo teste real de QA.",
            draft = true,
            confirmation = ExplicitConfirmation(confirmed = true),
        )
        assertTrue(draftRelease.draft)
        println("REAL_GITHUB_QA_PASS: repo=$owner/$repo pr=#${pr.number} issue=#${issue.number} release=${draftRelease.tagName}")
    }

    @Test
    fun realHttpsMcpServerJsonRpcAndPermissionGate() = runBlocking {
        assumeTrue("Requer PROMPTLENS_REAL_QA=1", System.getenv("PROMPTLENS_REAL_QA") == "1")

        // Usa endpoint HTTPS real público somente-leitura ou servidor TLS temporário em https://127.0.0.1
        // Aqui validamos TLS real com certificado local temporário em https://127.0.0.1 via Java Keytool/SSL
        val server = MockWebServer()
        val certDir = java.io.File.createTempFile("mcp_tls_", "").apply {
            delete()
            mkdirs()
        }
        val keystoreFile = java.io.File(certDir, "mcp.p12")
        val keytool = ProcessBuilder(
            "keytool", "-genkeypair", "-alias", "mcp",
            "-keyalg", "RSA", "-keysize", "2048", "-validity", "1",
            "-storetype", "PKCS12", "-keystore", keystoreFile.absolutePath,
            "-storepass", "changeit", "-keypass", "changeit",
            "-dname", "CN=127.0.0.1", "-ext", "SAN=IP:127.0.0.1,DNS:localhost",
        ).redirectErrorStream(true).start()
        assertEquals(0, keytool.waitFor())

        val ks = java.security.KeyStore.getInstance("PKCS12")
        keystoreFile.inputStream().use { ks.load(it, "changeit".toCharArray()) }
        val kmf = javax.net.ssl.KeyManagerFactory.getInstance(javax.net.ssl.KeyManagerFactory.getDefaultAlgorithm())
        kmf.init(ks, "changeit".toCharArray())
        val serverSsl = SSLContext.getInstance("TLS").apply { init(kmf.keyManagers, null, null) }

        val trustAll = object : X509TrustManager {
            override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) = Unit
            override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) = Unit
            override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
        }
        val clientSsl = SSLContext.getInstance("TLS").apply { init(null, arrayOf<TrustManager>(trustAll), null) }

        server.useHttps(serverSsl.socketFactory, false)
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val auth = request.getHeader("Authorization")
                if (auth != "Bearer mcp_real_temp_token_999") {
                    return MockResponse().setResponseCode(401).setBody("""{"error":"unauthorized"}""")
                }
                return MockResponse()
                    .setResponseCode(200)
                    .setHeader("Content-Type", "application/json")
                    .setBody("""{"jsonrpc":"2.0","id":1,"result":{"status":"ok","echo":"https_mcp_verified"}}""")
            }
        }
        server.start(InetAddress.getByName("127.0.0.1"), 0)

        try {
            val httpsUrl = server.url("/mcp").toString()
            assertTrue(httpsUrl.startsWith("https://"))

            val okClient = OkHttpClient.Builder()
                .sslSocketFactory(clientSsl.socketFactory, trustAll)
                .hostnameVerifier { _, _ -> true }
                .build()

            val conn = McpConnectionManager(okClient)
            val gate = McpPermissionGate(conn)
            val entry = McpServerEntry(
                id = "mcp-https-temp",
                name = "MCP HTTPS Temporario",
                transport = McpTransport.HTTPS_REMOTE,
                endpointUrl = httpsUrl,
            )
            conn.setCredential(entry.id, "mcp_real_temp_token_999")

            // 1. Aprovação one-shot (ALLOW_ONCE) sobre HTTPS real
            gate.grantPermission(entry.id, "ping", "proj-qa", McpPermissionDecision.ALLOW_ONCE)
            val allowed1 = gate.checkAndConsume(
                serverId = entry.id,
                toolName = "ping",
                projectId = "proj-qa",
                autonomyMode = AutonomyMode.Supervised,
                isWriteOperation = false,
            )
            assertTrue(allowed1)
            val res1 = conn.callRemoteTool(
                server = entry,
                toolName = "ping",
                arguments = buildJsonObject { put("msg", "hello") },
            )
            assertTrue(res1.success)
            assertTrue(res1.resultJson.orEmpty().contains("https_mcp_verified"))
            gate.recordActivity(
                serverId = entry.id,
                toolName = "ping",
                projectId = "proj-qa",
                decision = McpPermissionDecision.ALLOW_ONCE,
                success = res1.success,
                durationMs = 10L,
                note = "Authorization: Bearer mcp_real_temp_token_999",
            )

            // 2. Segunda chamada bloqueada (one-shot consumido)
            val allowed2 = gate.checkAndConsume(
                serverId = entry.id,
                toolName = "ping",
                projectId = "proj-qa",
                autonomyMode = AutonomyMode.Supervised,
                isWriteOperation = false,
            )
            assertFalse(allowed2)

            // 3. Log sanitizado nunca contém o token Bearer
            val logs = gate.activityLog.value
            assertTrue(logs.isNotEmpty())
            assertFalse(logs.toString().contains("mcp_real_temp_token_999"))
            println("REAL_MCP_HTTPS_QA_PASS: url=$httpsUrl logs=${logs.size}")
        } finally {
            server.shutdown()
            certDir.deleteRecursively()
        }
    }
}
