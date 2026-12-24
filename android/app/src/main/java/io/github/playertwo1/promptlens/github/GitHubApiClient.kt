package io.github.playertwo1.promptlens.github

import java.io.ByteArrayOutputStream
import java.io.IOException
import java.net.SocketTimeoutException
import java.net.URLEncoder
import java.util.Base64
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlin.coroutines.resumeWithException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.int
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import okhttp3.Call
import okhttp3.Callback
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response

/**
 * Cliente da API REST do GitHub (sem segredo embarcado).
 * Toda chamada de escrita respeita force = false e nunca escreve direto na branch padrão.
 */
interface GitHubApiClient {
    suspend fun requestDeviceCode(clientId: String, scopes: List<String>): GitHubDeviceCodePrompt
    suspend fun pollDeviceAccessToken(clientId: String, deviceCode: String): DeviceTokenPollResult
    suspend fun fetchUser(token: String): GitHubAccount
    suspend fun fetchRepositories(token: String): List<GitHubRepoSummary>
    suspend fun fetchBranches(token: String, owner: String, repo: String): List<GitHubBranch>
    suspend fun fetchBranchHeadSha(token: String, owner: String, repo: String, branch: String): String
    suspend fun fetchTree(token: String, owner: String, repo: String, sha: String): List<GitHubTreeEntry>
    suspend fun fetchFileContent(token: String, owner: String, repo: String, path: String, ref: String): String
    suspend fun createBranch(token: String, owner: String, repo: String, branchName: String, fromSha: String)
    suspend fun getCommitTreeSha(token: String, owner: String, repo: String, commitSha: String): String
    suspend fun createBlob(token: String, owner: String, repo: String, content: String): String
    suspend fun createTree(
        token: String,
        owner: String,
        repo: String,
        baseTreeSha: String,
        entries: List<GitHubTreeInput>,
    ): String

    suspend fun createCommit(
        token: String,
        owner: String,
        repo: String,
        message: String,
        treeSha: String,
        parentSha: String,
    ): String

    suspend fun updateBranchRef(
        token: String,
        owner: String,
        repo: String,
        branchName: String,
        sha: String,
        force: Boolean = false,
    )

    suspend fun getFileSha(token: String, owner: String, repo: String, path: String, ref: String): String?
    suspend fun commitFile(
        token: String,
        owner: String,
        repo: String,
        branch: String,
        path: String,
        content: String,
        message: String,
        existingFileSha: String?,
    ): String

    suspend fun findOpenPullRequest(
        token: String,
        owner: String,
        repo: String,
        headBranch: String,
        baseBranch: String,
    ): GitHubPullRequest?

    suspend fun createPullRequest(
        token: String,
        owner: String,
        repo: String,
        title: String,
        body: String,
        headBranch: String,
        baseBranch: String,
    ): GitHubPullRequest

    // --- A8d: Issues & Branches ---
    suspend fun listIssues(token: String, owner: String, repo: String, state: String = "open"): List<GitHubIssue>
    suspend fun getIssue(token: String, owner: String, repo: String, issueNumber: Int): GitHubIssue
    suspend fun createIssue(
        token: String,
        owner: String,
        repo: String,
        title: String,
        body: String,
        labels: List<String> = emptyList(),
    ): GitHubIssue

    suspend fun deleteBranch(token: String, owner: String, repo: String, branchName: String)

    // --- A8f: Actions & Notifications ---
    suspend fun listWorkflowRuns(
        token: String,
        owner: String,
        repo: String,
        branch: String? = null,
        headSha: String? = null,
    ): List<GitHubWorkflowRun>

    suspend fun listCheckSuites(token: String, owner: String, repo: String, ref: String): List<GitHubCheckSuite>
    suspend fun fetchJobLog(token: String, owner: String, repo: String, jobId: Long): String
    suspend fun listNotifications(token: String): List<GitHubNotification>
    suspend fun rerunWorkflow(token: String, owner: String, repo: String, runId: Long)

    // --- A8e: PR Review & Merge ---
    suspend fun getPullRequestDetail(token: String, owner: String, repo: String, prNumber: Int): GitHubPullRequestDetail
    suspend fun listPullRequestFiles(token: String, owner: String, repo: String, prNumber: Int): List<GitHubPullRequestFile>
    suspend fun listPullRequestComments(
        token: String,
        owner: String,
        repo: String,
        prNumber: Int,
    ): List<GitHubPullRequestComment>

    suspend fun submitPullRequestReview(
        token: String,
        owner: String,
        repo: String,
        prNumber: Int,
        commitId: String,
        event: GitHubReviewEvent,
        body: String,
    )

    suspend fun mergePullRequest(
        token: String,
        owner: String,
        repo: String,
        prNumber: Int,
        sha: String,
        mergeMethod: GitHubMergeMethod,
        commitTitle: String? = null,
    ): GitHubMergeResult

    // --- A8g: Releases & Tags ---
    suspend fun listReleases(token: String, owner: String, repo: String): List<GitHubRelease>
    suspend fun listTags(token: String, owner: String, repo: String): List<GitHubTag>
    suspend fun createRelease(
        token: String,
        owner: String,
        repo: String,
        tagName: String,
        targetCommitish: String,
        name: String,
        body: String,
        draft: Boolean,
        prerelease: Boolean,
    ): GitHubRelease

    suspend fun downloadBytes(token: String, url: String): ByteArray
}

class OkHttpGitHubApiClient(
    private val client: OkHttpClient = OkHttpClient(),
    private val apiBaseUrl: String = "https://api.github.com",
    private val oauthBaseUrl: String = "https://github.com",
    private val maxDownloadBytes: Long = DEFAULT_MAX_DOWNLOAD_BYTES,
) : GitHubApiClient {
    init {
        require(maxDownloadBytes > 0L) { "maxDownloadBytes must be positive" }
    }

    private val jsonMedia = "application/json; charset=utf-8".toMediaType()
    private val jsonParser = Json { ignoreUnknownKeys = true }

    override suspend fun requestDeviceCode(clientId: String, scopes: List<String>): GitHubDeviceCodePrompt =
        withContext(Dispatchers.IO) {
            val payload = buildJsonObject {
                put("client_id", clientId)
                put("scope", scopes.joinToString(" "))
            }
            val req = Request.Builder()
                .url("${oauthBaseUrl.trimEnd('/')}/login/device/code")
                .header("Accept", "application/json")
                .post(payload.toString().toRequestBody(jsonMedia))
                .build()
            val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonObject
            GitHubDeviceCodePrompt(
                deviceCode = obj.str("device_code"),
                userCode = obj.str("user_code"),
                verificationUri = obj.str("verification_uri"),
                expiresInSeconds = obj["expires_in"]?.jsonPrimitive?.intOrNull ?: 900,
                intervalSeconds = obj["interval"]?.jsonPrimitive?.intOrNull ?: 5,
            )
        }

    override suspend fun pollDeviceAccessToken(clientId: String, deviceCode: String): DeviceTokenPollResult =
        withContext(Dispatchers.IO) {
            val payload = buildJsonObject {
                put("client_id", clientId)
                put("device_code", deviceCode)
                put("grant_type", "urn:ietf:params:oauth:grant-type:device_code")
            }
            val req = Request.Builder()
                .url("${oauthBaseUrl.trimEnd('/')}/login/oauth/access_token")
                .header("Accept", "application/json")
                .post(payload.toString().toRequestBody(jsonMedia))
                .build()
            val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonObject
            val token = obj.optStr("access_token")
            if (token != null) {
                DeviceTokenPollResult.Authorized(token)
            } else {
                when (val error = obj.optStr("error").orEmpty()) {
                    "authorization_pending" -> DeviceTokenPollResult.Pending
                    "slow_down" -> DeviceTokenPollResult.SlowDown(
                        newIntervalSeconds = obj["interval"]?.jsonPrimitive?.intOrNull,
                    )
                    "expired_token" -> DeviceTokenPollResult.Expired
                    "access_denied" -> DeviceTokenPollResult.Denied
                    else -> {
                        val rawDetail = obj.optStr("error_description") ?: error.ifBlank { "unknown_error" }
                        val maskedDetail = if (deviceCode.isNotEmpty()) {
                            rawDetail.replace(deviceCode, "***")
                        } else {
                            rawDetail
                        }
                        throw GitHubError.AccessRevoked(maskedDetail)
                    }
                }
            }
        }

    override suspend fun fetchUser(token: String): GitHubAccount = withContext(Dispatchers.IO) {
        val req = apiRequest("/user", token).get().build()
        val (body, scopesHeader) = executeWithHeaders(req, branch = null)
        val obj = jsonParser.parseToJsonElement(body).jsonObject
        val scopes = scopesHeader?.split(',')?.map { it.trim() }?.filter { it.isNotEmpty() }.orEmpty()
        GitHubAccount(
            login = obj.str("login"),
            name = obj.optStr("name"),
            avatarUrl = obj.optStr("avatar_url"),
            scopes = scopes,
            id = obj["id"]?.jsonPrimitive?.longOrNull,
        )
    }

    override suspend fun fetchRepositories(token: String): List<GitHubRepoSummary> = withContext(Dispatchers.IO) {
        val req = apiRequest("/user/repos?per_page=50&sort=updated", token).get().build()
        val arr = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonArray
        arr.map { element ->
            val obj = element.jsonObject
            val ownerObj = obj["owner"]!!.jsonObject
            val permsObj = obj["permissions"] as? JsonObject
            val perms = buildList {
                if (permsObj?.get("pull")?.jsonPrimitive?.booleanOrNull == true) add("pull")
                if (permsObj?.get("push")?.jsonPrimitive?.booleanOrNull == true) add("push")
                if (permsObj?.get("admin")?.jsonPrimitive?.booleanOrNull == true) add("admin")
            }
            GitHubRepoSummary(
                id = obj["id"]!!.jsonPrimitive.long,
                owner = ownerObj.str("login"),
                name = obj.str("name"),
                fullName = obj.str("full_name"),
                defaultBranch = obj.optStr("default_branch") ?: "main",
                isPrivate = obj["private"]?.jsonPrimitive?.booleanOrNull ?: false,
                permissions = perms,
            )
        }
    }

    override suspend fun fetchBranches(token: String, owner: String, repo: String): List<GitHubBranch> =
        withContext(Dispatchers.IO) {
            val req = apiRequest("/repos/$owner/$repo/branches?per_page=50", token).get().build()
            val arr = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonArray
            arr.map { element ->
                val obj = element.jsonObject
                val commit = obj["commit"]!!.jsonObject
                GitHubBranch(
                    name = obj.str("name"),
                    headSha = commit.str("sha"),
                    isProtected = obj["protected"]?.jsonPrimitive?.booleanOrNull ?: false,
                )
            }
        }

    override suspend fun fetchBranchHeadSha(token: String, owner: String, repo: String, branch: String): String =
        withContext(Dispatchers.IO) {
            val encodedBranch = encodePath(branch)
            val req = apiRequest("/repos/$owner/$repo/git/ref/heads/$encodedBranch", token).get().build()
            val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = branch)).jsonObject
            obj["object"]!!.jsonObject.str("sha")
        }

    override suspend fun fetchTree(
        token: String,
        owner: String,
        repo: String,
        sha: String,
    ): List<GitHubTreeEntry> = withContext(Dispatchers.IO) {
        val req = apiRequest("/repos/$owner/$repo/git/trees/$sha?recursive=1", token).get().build()
        val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonObject
        val arr = obj["tree"]?.jsonArray ?: return@withContext emptyList()
        arr.map { element ->
            val item = element.jsonObject
            GitHubTreeEntry(
                path = item.str("path"),
                type = item.str("type"),
                sha = item.str("sha"),
                size = item["size"]?.jsonPrimitive?.longOrNull ?: 0L,
                mode = item.optStr("mode") ?: "100644",
            )
        }
    }

    override suspend fun fetchFileContent(
        token: String,
        owner: String,
        repo: String,
        path: String,
        ref: String,
    ): String = withContext(Dispatchers.IO) {
        val encodedPath = path.split('/').joinToString("/") { encodePath(it) }
        val encodedRef = URLEncoder.encode(ref, "UTF-8")
        val req = apiRequest("/repos/$owner/$repo/contents/$encodedPath?ref=$encodedRef", token).get().build()
        val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = ref)).jsonObject
        val encoded = obj.str("content").replace("\n", "")
        String(Base64.getDecoder().decode(encoded), Charsets.UTF_8)
    }

    override suspend fun createBranch(
        token: String,
        owner: String,
        repo: String,
        branchName: String,
        fromSha: String,
    ) {
        withContext(Dispatchers.IO) {
            val payload = buildJsonObject {
                put("ref", "refs/heads/$branchName")
                put("sha", fromSha)
            }
            val req = apiRequest("/repos/$owner/$repo/git/refs", token)
                .post(payload.toString().toRequestBody(jsonMedia))
                .build()
            executeForBody(req, branch = branchName)
        }
    }

    override suspend fun getCommitTreeSha(
        token: String,
        owner: String,
        repo: String,
        commitSha: String,
    ): String = withContext(Dispatchers.IO) {
        val req = apiRequest("/repos/$owner/$repo/git/commits/${encodePath(commitSha)}", token)
            .get()
            .build()
        val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonObject
        obj["tree"]!!.jsonObject.str("sha")
    }

    override suspend fun createBlob(
        token: String,
        owner: String,
        repo: String,
        content: String,
    ): String = withContext(Dispatchers.IO) {
        val base64Content = Base64.getEncoder().encodeToString(content.toByteArray(Charsets.UTF_8))
        val payload = buildJsonObject {
            put("content", base64Content)
            put("encoding", "base64")
        }
        val req = apiRequest("/repos/$owner/$repo/git/blobs", token)
            .post(payload.toString().toRequestBody(jsonMedia))
            .build()
        val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonObject
        obj.str("sha")
    }

    override suspend fun createTree(
        token: String,
        owner: String,
        repo: String,
        baseTreeSha: String,
        entries: List<GitHubTreeInput>,
    ): String = withContext(Dispatchers.IO) {
        val treeArray = JsonArray(
            entries.map { entry ->
                buildJsonObject {
                    put("path", entry.path)
                    put("mode", entry.mode)
                    put("type", entry.type)
                    if (entry.sha != null) {
                        put("sha", entry.sha)
                    } else if (entry.content != null) {
                        put("content", entry.content)
                    }
                }
            },
        )
        val payload = buildJsonObject {
            put("base_tree", baseTreeSha)
            put("tree", treeArray)
        }
        val req = apiRequest("/repos/$owner/$repo/git/trees", token)
            .post(payload.toString().toRequestBody(jsonMedia))
            .build()
        val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonObject
        obj.str("sha")
    }

    override suspend fun createCommit(
        token: String,
        owner: String,
        repo: String,
        message: String,
        treeSha: String,
        parentSha: String,
    ): String = withContext(Dispatchers.IO) {
        val payload = buildJsonObject {
            put("message", message)
            put("tree", treeSha)
            put("parents", JsonArray(listOf(JsonPrimitive(parentSha))))
        }
        val req = apiRequest("/repos/$owner/$repo/git/commits", token)
            .post(payload.toString().toRequestBody(jsonMedia))
            .build()
        val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonObject
        obj.str("sha")
    }

    override suspend fun updateBranchRef(
        token: String,
        owner: String,
        repo: String,
        branchName: String,
        sha: String,
        force: Boolean,
    ) {
        if (force) {
            throw GitHubError.PolicyViolation("Force push is strictly forbidden (force must be false)")
        }
        withContext(Dispatchers.IO) {
            val payload = buildJsonObject {
                put("sha", sha)
                put("force", false)
            }
            val req = apiRequest("/repos/$owner/$repo/git/refs/heads/${encodePath(branchName)}", token)
                .patch(payload.toString().toRequestBody(jsonMedia))
                .build()
            executeForBody(req, branch = branchName)
        }
    }

    override suspend fun getFileSha(
        token: String,
        owner: String,
        repo: String,
        path: String,
        ref: String,
    ): String? = withContext(Dispatchers.IO) {
        val encodedPath = path.split('/').joinToString("/") { encodePath(it) }
        val encodedRef = URLEncoder.encode(ref, "UTF-8")
        val req = apiRequest("/repos/$owner/$repo/contents/$encodedPath?ref=$encodedRef", token).get().build()
        try {
            val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = ref)).jsonObject
            obj.optStr("sha")
        } catch (e: GitHubError.ApiFailure) {
            if (e.statusCode == 404) null else throw e
        }
    }

    override suspend fun commitFile(
        token: String,
        owner: String,
        repo: String,
        branch: String,
        path: String,
        content: String,
        message: String,
        existingFileSha: String?,
    ): String = withContext(Dispatchers.IO) {
        val encodedPath = path.split('/').joinToString("/") { encodePath(it) }
        val base64Content = Base64.getEncoder().encodeToString(content.toByteArray(Charsets.UTF_8))
        val payload = buildJsonObject {
            put("message", message)
            put("content", base64Content)
            put("branch", branch)
            if (existingFileSha != null) {
                put("sha", existingFileSha)
            }
        }
        val req = apiRequest("/repos/$owner/$repo/contents/$encodedPath", token)
            .put(payload.toString().toRequestBody(jsonMedia))
            .build()
        val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = branch)).jsonObject
        obj["commit"]!!.jsonObject.str("sha")
    }

    override suspend fun findOpenPullRequest(
        token: String,
        owner: String,
        repo: String,
        headBranch: String,
        baseBranch: String,
    ): GitHubPullRequest? = withContext(Dispatchers.IO) {
        val headParam = URLEncoder.encode("$owner:$headBranch", "UTF-8")
        val baseParam = URLEncoder.encode(baseBranch, "UTF-8")
        val req = apiRequest("/repos/$owner/$repo/pulls?state=open&head=$headParam&base=$baseParam", token)
            .get()
            .build()
        val arr = jsonParser.parseToJsonElement(executeForBody(req, branch = baseBranch)).jsonArray
        if (arr.isEmpty()) return@withContext null
        parsePullRequest(arr[0].jsonObject)
    }

    override suspend fun createPullRequest(
        token: String,
        owner: String,
        repo: String,
        title: String,
        body: String,
        headBranch: String,
        baseBranch: String,
    ): GitHubPullRequest = withContext(Dispatchers.IO) {
        val payload = buildJsonObject {
            put("title", title)
            put("body", body)
            put("head", headBranch)
            put("base", baseBranch)
        }
        val req = apiRequest("/repos/$owner/$repo/pulls", token)
            .post(payload.toString().toRequestBody(jsonMedia))
            .build()
        val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = baseBranch)).jsonObject
        parsePullRequest(obj)
    }

    override suspend fun listIssues(
        token: String,
        owner: String,
        repo: String,
        state: String,
    ): List<GitHubIssue> = withContext(Dispatchers.IO) {
        val req = apiRequest("/repos/$owner/$repo/issues?state=${encodePath(state)}&per_page=50", token)
            .get()
            .build()
        val arr = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonArray
        arr.map { parseIssue(it.jsonObject) }.filter { !it.isPullRequest }
    }

    override suspend fun getIssue(
        token: String,
        owner: String,
        repo: String,
        issueNumber: Int,
    ): GitHubIssue = withContext(Dispatchers.IO) {
        val req = apiRequest("/repos/$owner/$repo/issues/$issueNumber", token).get().build()
        val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonObject
        parseIssue(obj)
    }

    override suspend fun createIssue(
        token: String,
        owner: String,
        repo: String,
        title: String,
        body: String,
        labels: List<String>,
    ): GitHubIssue = withContext(Dispatchers.IO) {
        val payload = buildJsonObject {
            put("title", title)
            put("body", body)
            if (labels.isNotEmpty()) {
                put("labels", kotlinx.serialization.json.JsonArray(labels.map { kotlinx.serialization.json.JsonPrimitive(it) }))
            }
        }
        val req = apiRequest("/repos/$owner/$repo/issues", token)
            .post(payload.toString().toRequestBody(jsonMedia))
            .build()
        val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonObject
        parseIssue(obj)
    }

    override suspend fun deleteBranch(
        token: String,
        owner: String,
        repo: String,
        branchName: String,
    ): Unit = withContext(Dispatchers.IO) {
        val req = apiRequest("/repos/$owner/$repo/git/refs/heads/${encodePath(branchName)}", token)
            .delete()
            .build()
        executeForBody(req, branch = branchName)
    }

    override suspend fun listWorkflowRuns(
        token: String,
        owner: String,
        repo: String,
        branch: String?,
        headSha: String?,
    ): List<GitHubWorkflowRun> = withContext(Dispatchers.IO) {
        val params = buildList {
            if (!branch.isNullOrBlank()) add("branch=${encodePath(branch)}")
            if (!headSha.isNullOrBlank()) add("head_sha=${encodePath(headSha)}")
            add("per_page=30")
        }.joinToString("&")
        val req = apiRequest("/repos/$owner/$repo/actions/runs?$params", token).get().build()
        val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = branch)).jsonObject
        val arr = obj["workflow_runs"]?.jsonArray ?: return@withContext emptyList()
        arr.map { element ->
            val run = element.jsonObject
            GitHubWorkflowRun(
                id = run["id"]!!.jsonPrimitive.long,
                name = run.optStr("name") ?: "workflow",
                headBranch = run.optStr("head_branch").orEmpty(),
                headSha = run.optStr("head_sha").orEmpty(),
                status = run.optStr("status") ?: "unknown",
                conclusion = run.optStr("conclusion"),
                htmlUrl = run.optStr("html_url").orEmpty(),
                runAttempt = run["run_attempt"]?.jsonPrimitive?.intOrNull ?: 1,
            )
        }
    }

    override suspend fun listCheckSuites(
        token: String,
        owner: String,
        repo: String,
        ref: String,
    ): List<GitHubCheckSuite> = withContext(Dispatchers.IO) {
        val req = apiRequest("/repos/$owner/$repo/commits/${encodePath(ref)}/check-suites?per_page=30", token)
            .get()
            .build()
        val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonObject
        val arr = obj["check_suites"]?.jsonArray ?: return@withContext emptyList()
        arr.map { element ->
            val suite = element.jsonObject
            val appName = (suite["app"] as? JsonObject)?.optStr("name") ?: "check"
            GitHubCheckSuite(
                id = suite["id"]!!.jsonPrimitive.long,
                appName = appName,
                headBranch = suite.optStr("head_branch"),
                headSha = suite.optStr("head_sha") ?: ref,
                status = suite.optStr("status") ?: "unknown",
                conclusion = suite.optStr("conclusion"),
            )
        }
    }

    override suspend fun fetchJobLog(
        token: String,
        owner: String,
        repo: String,
        jobId: Long,
    ): String = withContext(Dispatchers.IO) {
        val req = apiRequest("/repos/$owner/$repo/actions/jobs/$jobId/logs", token).get().build()
        executeForBody(req, branch = null)
    }

    override suspend fun listNotifications(token: String): List<GitHubNotification> = withContext(Dispatchers.IO) {
        val req = apiRequest("/notifications?per_page=50", token).get().build()
        val arr = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonArray
        arr.map { element ->
            val obj = element.jsonObject
            val repoObj = obj["repository"]?.jsonObject
            val subjectObj = obj["subject"]?.jsonObject
            GitHubNotification(
                id = obj.str("id"),
                repoFullName = repoObj?.optStr("full_name").orEmpty(),
                subjectTitle = subjectObj?.optStr("title").orEmpty(),
                subjectType = subjectObj?.optStr("type").orEmpty(),
                reason = obj.optStr("reason").orEmpty(),
                unread = obj["unread"]?.jsonPrimitive?.booleanOrNull ?: false,
                updatedAt = obj.optStr("updated_at").orEmpty(),
            )
        }
    }

    override suspend fun rerunWorkflow(
        token: String,
        owner: String,
        repo: String,
        runId: Long,
    ): Unit = withContext(Dispatchers.IO) {
        val req = apiRequest("/repos/$owner/$repo/actions/runs/$runId/rerun", token)
            .post("".toRequestBody(jsonMedia))
            .build()
        executeForBody(req, branch = null)
    }

    override suspend fun getPullRequestDetail(
        token: String,
        owner: String,
        repo: String,
        prNumber: Int,
    ): GitHubPullRequestDetail = withContext(Dispatchers.IO) {
        val req = apiRequest("/repos/$owner/$repo/pulls/$prNumber", token).get().build()
        val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonObject
        val head = obj["head"]!!.jsonObject
        val base = obj["base"]!!.jsonObject
        GitHubPullRequestDetail(
            number = obj["number"]!!.jsonPrimitive.int,
            title = obj.str("title"),
            body = obj.optStr("body").orEmpty(),
            headBranch = head.str("ref"),
            headSha = head.str("sha"),
            baseBranch = base.str("ref"),
            baseSha = base.str("sha"),
            htmlUrl = obj.str("html_url"),
            state = obj.str("state"),
            draft = obj["draft"]?.jsonPrimitive?.booleanOrNull ?: false,
            mergeable = obj["mergeable"]?.jsonPrimitive?.booleanOrNull,
            mergeableState = obj.optStr("mergeable_state") ?: "unknown",
        )
    }

    override suspend fun listPullRequestFiles(
        token: String,
        owner: String,
        repo: String,
        prNumber: Int,
    ): List<GitHubPullRequestFile> = withContext(Dispatchers.IO) {
        val req = apiRequest("/repos/$owner/$repo/pulls/$prNumber/files?per_page=100", token).get().build()
        val arr = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonArray
        arr.map { element ->
            val obj = element.jsonObject
            val patch = obj.optStr("patch")
            GitHubPullRequestFile(
                filename = obj.str("filename"),
                status = obj.optStr("status") ?: "modified",
                additions = obj["additions"]?.jsonPrimitive?.intOrNull ?: 0,
                deletions = obj["deletions"]?.jsonPrimitive?.intOrNull ?: 0,
                patch = patch,
                isBinary = patch == null,
                isTruncated = (patch?.length ?: 0) >= 65_000,
            )
        }
    }

    override suspend fun listPullRequestComments(
        token: String,
        owner: String,
        repo: String,
        prNumber: Int,
    ): List<GitHubPullRequestComment> = withContext(Dispatchers.IO) {
        val req = apiRequest("/repos/$owner/$repo/pulls/$prNumber/comments?per_page=100", token).get().build()
        val arr = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonArray
        arr.map { element ->
            val obj = element.jsonObject
            val user = obj["user"]?.jsonObject
            GitHubPullRequestComment(
                id = obj["id"]!!.jsonPrimitive.long,
                authorLogin = user?.optStr("login").orEmpty(),
                body = obj.optStr("body").orEmpty(),
                path = obj.optStr("path"),
                line = obj["line"]?.jsonPrimitive?.intOrNull,
                htmlUrl = obj.optStr("html_url").orEmpty(),
            )
        }
    }

    override suspend fun submitPullRequestReview(
        token: String,
        owner: String,
        repo: String,
        prNumber: Int,
        commitId: String,
        event: GitHubReviewEvent,
        body: String,
    ): Unit = withContext(Dispatchers.IO) {
        val payload = buildJsonObject {
            put("commit_id", commitId)
            put("event", event.name)
            put("body", body)
        }
        val req = apiRequest("/repos/$owner/$repo/pulls/$prNumber/reviews", token)
            .post(payload.toString().toRequestBody(jsonMedia))
            .build()
        executeForBody(req, branch = null)
    }

    override suspend fun mergePullRequest(
        token: String,
        owner: String,
        repo: String,
        prNumber: Int,
        sha: String,
        mergeMethod: GitHubMergeMethod,
        commitTitle: String?,
    ): GitHubMergeResult = withContext(Dispatchers.IO) {
        val payload = buildJsonObject {
            put("sha", sha)
            put("merge_method", mergeMethod.apiValue)
            if (!commitTitle.isNullOrBlank()) put("commit_title", commitTitle)
        }
        val req = apiRequest("/repos/$owner/$repo/pulls/$prNumber/merge", token)
            .put(payload.toString().toRequestBody(jsonMedia))
            .build()
        val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonObject
        GitHubMergeResult(
            merged = obj["merged"]?.jsonPrimitive?.booleanOrNull ?: false,
            sha = obj.optStr("sha"),
            message = obj.optStr("message").orEmpty(),
        )
    }

    override suspend fun listReleases(
        token: String,
        owner: String,
        repo: String,
    ): List<GitHubRelease> = withContext(Dispatchers.IO) {
        val req = apiRequest("/repos/$owner/$repo/releases?per_page=30", token).get().build()
        val arr = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonArray
        arr.map { parseRelease(it.jsonObject) }
    }

    override suspend fun listTags(
        token: String,
        owner: String,
        repo: String,
    ): List<GitHubTag> = withContext(Dispatchers.IO) {
        val req = apiRequest("/repos/$owner/$repo/tags?per_page=50", token).get().build()
        val arr = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonArray
        arr.map { element ->
            val obj = element.jsonObject
            GitHubTag(
                name = obj.str("name"),
                commitSha = obj["commit"]!!.jsonObject.str("sha"),
            )
        }
    }

    override suspend fun createRelease(
        token: String,
        owner: String,
        repo: String,
        tagName: String,
        targetCommitish: String,
        name: String,
        body: String,
        draft: Boolean,
        prerelease: Boolean,
    ): GitHubRelease = withContext(Dispatchers.IO) {
        val payload = buildJsonObject {
            put("tag_name", tagName)
            put("target_commitish", targetCommitish)
            put("name", name)
            put("body", body)
            put("draft", draft)
            put("prerelease", prerelease)
        }
        val req = apiRequest("/repos/$owner/$repo/releases", token)
            .post(payload.toString().toRequestBody(jsonMedia))
            .build()
        val obj = jsonParser.parseToJsonElement(executeForBody(req, branch = null)).jsonObject
        parseRelease(obj)
    }

    override suspend fun downloadBytes(token: String, url: String): ByteArray = withContext(Dispatchers.IO) {
        validateDownloadUrl(url)
        val req = Request.Builder()
            .url(url)
            .header("Authorization", "Bearer $token")
            .header("Accept", "application/octet-stream")
            .get()
            .build()
        val response = client.newCall(req).awaitResponse()
        response.use { res ->
            if (!res.isSuccessful) {
                throw GitHubError.ApiFailure(res.code, "Failed to download artifact: HTTP ${res.code}")
            }
            val body = res.body ?: return@withContext ByteArray(0)
            val contentLength = body.contentLength()
            if (contentLength > maxDownloadBytes) {
                throw GitHubError.PolicyViolation(
                    "Artifact size ($contentLength bytes) exceeds limit ($maxDownloadBytes bytes)",
                )
            }
            try {
                val out = ByteArrayOutputStream()
                val buffer = ByteArray(DOWNLOAD_BUFFER_BYTES)
                var totalRead = 0L
                body.byteStream().use { input ->
                    while (true) {
                        currentCoroutineContext().ensureActive()
                        val read = input.read(buffer)
                        if (read == -1) break
                        totalRead += read
                        if (totalRead > maxDownloadBytes) {
                            throw GitHubError.PolicyViolation(
                                "Artifact download exceeded limit ($maxDownloadBytes bytes)",
                            )
                        }
                        out.write(buffer, 0, read)
                    }
                }
                out.toByteArray()
            } catch (e: IOException) {
                currentCoroutineContext().ensureActive()
                if (e is SocketTimeoutException) {
                    throw GitHubError.NetworkTimeout(e.message ?: "timeout")
                }
                throw GitHubError.ApiFailure(0, e.message ?: "io_error")
            }
        }
    }

    private fun validateDownloadUrl(url: String) {
        val parsed = url.toHttpUrlOrNull()
            ?: throw GitHubError.PolicyViolation("Invalid artifact download URL")
        val configuredApi = apiBaseUrl.toHttpUrlOrNull()
        if (configuredApi != null &&
            parsed.scheme.equals(configuredApi.scheme, ignoreCase = true) &&
            parsed.host.equals(configuredApi.host, ignoreCase = true) &&
            parsed.port == configuredApi.port
        ) {
            return
        }
        val host = parsed.host.lowercase()
        val allowedHost = host == "github.com" ||
            host == "api.github.com" ||
            host == "codeload.github.com" ||
            host == "uploads.github.com" ||
            host == "githubusercontent.com" ||
            host.endsWith(".githubusercontent.com")
        if (!parsed.isHttps || !allowedHost) {
            throw GitHubError.PolicyViolation("Artifact download blocked for untrusted host or insecure scheme")
        }
    }

    private fun parseIssue(obj: JsonObject): GitHubIssue {
        val user = obj["user"]?.jsonObject
        val labels = obj["labels"]?.jsonArray?.mapNotNull { it.jsonObject.optStr("name") }.orEmpty()
        val assignees = obj["assignees"]?.jsonArray?.mapNotNull { it.jsonObject.optStr("login") }.orEmpty()
        return GitHubIssue(
            number = obj["number"]!!.jsonPrimitive.int,
            title = obj.str("title"),
            body = obj.optStr("body").orEmpty(),
            state = obj.str("state"),
            htmlUrl = obj.str("html_url"),
            authorLogin = user?.optStr("login").orEmpty(),
            labels = labels,
            assignees = assignees,
            isPullRequest = obj.containsKey("pull_request"),
        )
    }

    private fun parseRelease(obj: JsonObject): GitHubRelease {
        val assets = obj["assets"]?.jsonArray?.map { assetEl ->
            val a = assetEl.jsonObject
            GitHubReleaseAsset(
                id = a["id"]!!.jsonPrimitive.long,
                name = a.str("name"),
                size = a["size"]?.jsonPrimitive?.longOrNull ?: 0L,
                downloadUrl = a.str("browser_download_url"),
                contentType = a.optStr("content_type") ?: "application/octet-stream",
            )
        }.orEmpty()
        return GitHubRelease(
            id = obj["id"]!!.jsonPrimitive.long,
            tagName = obj.str("tag_name"),
            targetCommitish = obj.optStr("target_commitish").orEmpty(),
            name = obj.optStr("name") ?: obj.str("tag_name"),
            body = obj.optStr("body").orEmpty(),
            draft = obj["draft"]?.jsonPrimitive?.booleanOrNull ?: false,
            prerelease = obj["prerelease"]?.jsonPrimitive?.booleanOrNull ?: false,
            htmlUrl = obj.str("html_url"),
            assets = assets,
        )
    }

    private fun parsePullRequest(obj: JsonObject): GitHubPullRequest {
        val head = obj["head"]!!.jsonObject
        val base = obj["base"]!!.jsonObject
        return GitHubPullRequest(
            number = obj["number"]!!.jsonPrimitive.int,
            title = obj.str("title"),
            body = obj.optStr("body").orEmpty(),
            headBranch = head.str("ref"),
            baseBranch = base.str("ref"),
            htmlUrl = obj.str("html_url"),
            state = obj.str("state"),
        )
    }

    private fun JsonObject.str(key: String): String =
        this[key]?.jsonPrimitive?.content ?: throw IllegalStateException("Missing JSON field: $key")

    private fun JsonObject.optStr(key: String): String? =
        this[key]?.jsonPrimitive?.content?.takeIf { it.isNotBlank() && it != "null" }

    private fun apiRequest(path: String, token: String): Request.Builder = Request.Builder()
        .url("${apiBaseUrl.trimEnd('/')}$path")
        .header("Accept", "application/vnd.github+json")
        .header("Authorization", "Bearer $token")
        .header("X-GitHub-Api-Version", "2022-11-28")

    private fun encodePath(segment: String): String =
        URLEncoder.encode(segment, "UTF-8").replace("+", "%20")

    private suspend fun executeForBody(request: Request, branch: String?): String =
        executeWithHeaders(request, branch).first

    private suspend fun executeWithHeaders(request: Request, branch: String?): Pair<String, String?> {
        val response = client.newCall(request).awaitResponse()

        response.use { res ->
            val body = try {
                res.body?.string().orEmpty()
            } catch (e: IOException) {
                currentCoroutineContext().ensureActive()
                if (e is SocketTimeoutException) {
                    throw GitHubError.NetworkTimeout(e.message ?: "timeout")
                }
                throw GitHubError.ApiFailure(0, e.message ?: "io_error")
            }
            if (res.isSuccessful) {
                return body to res.header("X-OAuth-Scopes")
            }
            val message = runCatching {
                jsonParser.parseToJsonElement(body).jsonObject.optStr("message")
            }.getOrNull() ?: body.ifBlank { "HTTP ${res.code}" }

            when (res.code) {
                401 -> throw GitHubError.AccessRevoked(message)
                429 -> throw GitHubError.RateLimited(res.header("Retry-After")?.toLongOrNull())
                403 -> {
                    val remaining = res.header("X-RateLimit-Remaining")?.toIntOrNull()
                    if (remaining == 0 || message.contains("rate limit", ignoreCase = true)) {
                        throw GitHubError.RateLimited(res.header("Retry-After")?.toLongOrNull())
                    }
                    if (message.contains("protected", ignoreCase = true)) {
                        throw GitHubError.ProtectedBranch(branch ?: "unknown")
                    }
                    throw GitHubError.AccessRevoked(message)
                }
                409 -> throw GitHubError.Divergence("expected", message)
                422 -> {
                    if (message.contains("protected", ignoreCase = true)) {
                        throw GitHubError.ProtectedBranch(branch ?: "unknown")
                    }
                    if (message.contains("already exists", ignoreCase = true) ||
                        message.contains("conflict", ignoreCase = true) ||
                        message.contains("does not match", ignoreCase = true) ||
                        message.contains("fast forward", ignoreCase = true) ||
                        message.contains("fast-forward", ignoreCase = true)
                    ) {
                        throw GitHubError.Divergence("expected", message)
                    }
                    throw GitHubError.ApiFailure(res.code, message)
                }
                else -> throw GitHubError.ApiFailure(res.code, message)
            }
        }
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    private suspend fun Call.awaitResponse(): Response = suspendCancellableCoroutine { continuation ->
        continuation.invokeOnCancellation {
            cancel()
        }
        enqueue(
            object : Callback {
                override fun onResponse(call: Call, response: Response) {
                    if (continuation.isActive) {
                        continuation.resume(response) { _, value, _ -> value.close() }
                    } else {
                        response.close()
                    }
                }

                override fun onFailure(call: Call, e: IOException) {
                    if (continuation.isCancelled || call.isCanceled()) {
                        if (continuation.isActive) {
                            continuation.cancel(CancellationException("GitHub HTTP request cancelled", e))
                        }
                        return
                    }
                    if (!continuation.isActive) {
                        return
                    }
                    val mapped = if (e is SocketTimeoutException) {
                        GitHubError.NetworkTimeout(e.message ?: "timeout")
                    } else {
                        GitHubError.ApiFailure(0, e.message ?: "io_error")
                    }
                    continuation.resumeWithException(mapped)
                }
            },
        )
    }

    companion object {
        const val DEFAULT_MAX_DOWNLOAD_BYTES: Long = 10L * 1024L * 1024L
        private const val DOWNLOAD_BUFFER_BYTES: Int = 8 * 1024
    }
}
