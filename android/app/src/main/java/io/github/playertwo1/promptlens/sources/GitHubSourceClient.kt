package io.github.playertwo1.promptlens.sources

import io.github.playertwo1.promptlens.project.ProjectStore
import java.io.IOException
import java.net.URLEncoder
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.longOrNull
import okhttp3.OkHttpClient
import okhttp3.Response

/** Repositório ao alcance da conta. O [id] não muda quando o repositório é renomeado ou transferido. */
data class GitHubRepoItem(
    val id: Long,
    val fullName: String,
    val defaultBranch: String,
    val isPrivate: Boolean,
    val language: String? = null,
    val canRead: Boolean = true,
)

/** Uma página de uma lista do GitHub. [hasMore] vem do cabeçalho `Link`: lista vazia nunca se confunde com erro. */
data class GitHubPage<T>(val items: List<T>, val hasMore: Boolean)

/** Item de uma pasta em uma revisão. [sha] identifica o conteúdo. */
data class GitHubEntry(val path: String, val sha: String, val kind: Kind, val size: Long = 0L) {
    enum class Kind { Folder, File, Protected, Other }

    val name: String get() = path.substringAfterLast('/')
}

data class GitHubFolder(val entries: List<GitHubEntry>, val truncated: Boolean)

/**
 * Leitura de repositórios pela API REST do GitHub. Só faz GET: nada é criado nem alterado na origem.
 *
 * O repositório é tratado pelo id e o arquivo pelo caminho dentro de um commit fixo. O conteúdo é lido pelo
 * blob encontrado na árvore, então um link simbólico não leva a um arquivo protegido.
 */
class GitHubSourceClient(
    token: suspend () -> String?,
    client: OkHttpClient = OkHttpClient(),
    baseUrl: String = DEFAULT_BASE_URL,
    private val maxBytes: Int = DriveClient.DEFAULT_MAX_BYTES,
    private val nowMs: () -> Long = { System.currentTimeMillis() },
) : RemoteReader {
    private val base = baseUrl.trimEnd('/')
    private val json = Json { ignoreUnknownKeys = true }

    // O GitHub não renova token sem a pessoa: depois do primeiro 401 não há segunda tentativa.
    private val http = RemoteHttp(
        token = { force -> if (force) null else token() },
        client = client,
        headers = mapOf("Accept" to "application/vnd.github+json", "X-GitHub-Api-Version" to "2022-11-28"),
        mapError = ::mapError,
    )

    suspend fun repositories(page: Int): RemoteResult<GitHubPage<GitHubRepoItem>> =
        page("$base/user/repos?per_page=$PAGE_SIZE&sort=pushed&page=$page", ::repo)

    suspend fun repository(id: Long): RemoteResult<GitHubRepoItem> =
        get("$base/repositories/$id") { body, _ -> (body as? JsonObject)?.let(::repo) }

    suspend fun branches(repoId: Long, page: Int): RemoteResult<GitHubPage<String>> =
        page("$base/repositories/$repoId/branches?per_page=$PAGE_SIZE&page=$page") { it.text("name") }

    /** Commit atual da branch. [SourceState.Removed] quando ela não existe mais. */
    suspend fun head(repoId: Long, branch: String): RemoteResult<String> =
        get("$base/repositories/$repoId/git/ref/heads/${encodePath(branch)}") { body, _ ->
            ((body as? JsonObject)?.get("object") as? JsonObject)?.text("sha")
        }

    /** Uma pasta, um nível por vez: o repositório inteiro nunca é baixado. [treeish] é um commit ou uma árvore. */
    suspend fun folder(repoId: Long, treeish: String, parent: String = ""): RemoteResult<GitHubFolder> {
        if (!SHA.matches(treeish)) return RemoteResult.Failure(SourceState.Failed(reason = "invalid_sha"))
        return get("$base/repositories/$repoId/git/trees/$treeish", TREE_MAX_BYTES) { body, _ ->
            val root = body as? JsonObject ?: return@get null
            val tree = root["tree"] as? JsonArray ?: return@get null
            GitHubFolder(
                entries = tree.mapNotNull { entry(it as? JsonObject, parent) }
                    .sortedWith(compareBy({ it.kind != GitHubEntry.Kind.Folder }, { it.name.lowercase() })),
                truncated = root.flag("truncated") ?: false,
            )
        }
    }

    /** Confirma o repositório e o arquivo na revisão aprovada: ler os dados do repositório não prova acesso ao conteúdo. */
    override suspend fun item(source: SourceRef): RemoteResult<RemoteItem> {
        val id = source.itemId.toLongOrNull()
        val path = source.path
        if (id == null || path == null) return RemoteResult.Failure(SourceState.Failed(reason = "invalid_source"))
        val repo = when (val result = repository(id)) {
            is RemoteResult.Failure -> return result
            is RemoteResult.Ok -> result.value
        }
        val entry = when {
            !repo.canRead -> null
            else -> when (val result = locate(id, path, source.revision)) {
                is RemoteResult.Failure -> return result
                is RemoteResult.Ok -> result.value
            }
        }
        return RemoteResult.Ok(
            RemoteItem(
                id = source.itemId,
                name = source.name,
                mimeType = source.mimeType,
                // A revisão é a que a pessoa aprovou, não a mais nova da branch.
                version = source.revision,
                canDownload = repo.canRead,
                container = repo.fullName,
                contentId = entry?.sha,
            ),
        )
    }

    override suspend fun text(source: SourceRef, item: RemoteItem): RemoteResult<RemoteText> {
        val id = source.itemId.toLongOrNull()
        val sha = item.contentId
        if (id == null || sha == null) return RemoteResult.Failure(SourceState.Failed(reason = "invalid_source"))
        return blob(id, sha)
    }

    /** Texto de [path] em [commit]. Arquivo ausente nessa revisão é [SourceState.Removed]. */
    suspend fun file(repoId: Long, path: String, commit: String): RemoteResult<RemoteText> =
        when (val found = locate(repoId, path, commit)) {
            is RemoteResult.Failure -> found
            is RemoteResult.Ok -> blob(repoId, found.value.sha)
        }

    private suspend fun locate(repoId: Long, path: String, commit: String): RemoteResult<GitHubEntry> {
        val segments = path.split('/')
        if (segments.any { it.isEmpty() || it == "." || it == ".." }) return RemoteResult.Failure(SourceState.Unsupported)
        var treeish = commit
        var parent = ""
        segments.forEachIndexed { index, segment ->
            val folder = when (val result = folder(repoId, treeish, parent)) {
                is RemoteResult.Failure -> return result
                is RemoteResult.Ok -> result.value
            }
            val found = folder.entries.firstOrNull { it.name == segment }
                ?: return RemoteResult.Failure(if (folder.truncated) SourceState.TooLarge else SourceState.Removed)
            if (index == segments.lastIndex) {
                return if (found.kind == GitHubEntry.Kind.File) RemoteResult.Ok(found) else RemoteResult.Failure(SourceState.Unsupported)
            }
            if (found.kind != GitHubEntry.Kind.Folder) return RemoteResult.Failure(SourceState.Removed)
            treeish = found.sha
            parent = found.path
        }
        return RemoteResult.Failure(SourceState.Removed)
    }

    private suspend fun blob(repoId: Long, sha: String): RemoteResult<RemoteText> = withContext(Dispatchers.IO) {
        http.get("$base/repositories/$repoId/git/blobs/$sha", mapOf("Accept" to "application/vnd.github.raw+json")) { response ->
            val (bytes, truncated) = DriveClient.readBoundedBytes(response.body?.byteStream(), maxBytes)
            if (ProjectStore.isBinaryContent(bytes)) {
                RemoteResult.Failure(SourceState.Unsupported)
            } else {
                RemoteResult.Ok(RemoteText(DriveClient.decodeUtf8Safely(bytes, truncated), truncated))
            }
        }
    }

    private suspend fun <T> page(url: String, map: (JsonObject) -> T?): RemoteResult<GitHubPage<T>> =
        get(url) { body, response ->
            (body as? JsonArray)?.let { array ->
                GitHubPage(array.mapNotNull { (it as? JsonObject)?.let(map) }, response.header("Link").orEmpty().contains("rel=\"next\""))
            }
        }

    /** [parse] devolve nulo quando a resposta não tem a forma esperada. */
    private suspend fun <T : Any> get(
        url: String,
        limit: Int = JSON_MAX_BYTES,
        parse: (JsonElement, Response) -> T?,
    ): RemoteResult<T> = withContext(Dispatchers.IO) {
        http.get(url) { response ->
            val (bytes, cut) = DriveClient.readBoundedBytes(response.body?.byteStream(), limit)
            val value = if (cut) null else parseJson(bytes)?.let { parse(it, response) }
            when {
                cut -> RemoteResult.Failure(SourceState.TooLarge)
                value == null -> RemoteResult.Failure(SourceState.Failed(reason = "invalid_json"))
                else -> RemoteResult.Ok(value)
            }
        }
    }

    private fun repo(obj: JsonObject): GitHubRepoItem? {
        val id = (obj["id"] as? JsonPrimitive)?.longOrNull ?: return null
        return GitHubRepoItem(
            id = id,
            fullName = obj.text("full_name") ?: return null,
            defaultBranch = obj.text("default_branch") ?: "main",
            isPrivate = obj.flag("private") ?: false,
            language = obj.text("language"),
            canRead = (obj["permissions"] as? JsonObject)?.flag("pull") ?: true,
        )
    }

    private fun entry(obj: JsonObject?, parent: String): GitHubEntry? {
        val name = obj?.text("path") ?: return null
        val sha = obj.text("sha")?.takeIf(SHA::matches) ?: return null
        val path = if (parent.isEmpty()) name else "$parent/$name"
        val folder = obj.text("type") == "tree"
        val kind = when {
            ProjectStore.shouldIgnoreEntry(path, folder) -> GitHubEntry.Kind.Protected
            folder -> GitHubEntry.Kind.Folder
            // 120000 é link simbólico e "commit" é submódulo: nenhum dos dois é um arquivo desta revisão.
            obj.text("type") == "blob" && obj.text("mode") != "120000" -> GitHubEntry.Kind.File
            else -> GitHubEntry.Kind.Other
        }
        return GitHubEntry(path, sha, kind, (obj["size"] as? JsonPrimitive)?.longOrNull ?: 0L)
    }

    private fun mapError(response: Response): SourceState {
        val message = try {
            val body = DriveClient.readBoundedBytes(response.body?.byteStream(), ERROR_MAX_BYTES).first
            (parseJson(body) as? JsonObject)?.text("message").orEmpty()
        } catch (_: IOException) {
            ""
        }
        val retryAfter = response.header("Retry-After")?.trim()?.toLongOrNull()
        val exhausted = response.header("X-RateLimit-Remaining")?.trim() == "0"
        val wait = retryAfter ?: response.header("X-RateLimit-Reset")?.trim()?.toLongOrNull()
            ?.takeIf { exhausted }?.let { (it - nowMs() / 1000).coerceAtLeast(1) }
        return when (response.code) {
            429 -> SourceState.RateLimited(wait)
            403 -> if (exhausted || retryAfter != null || message.contains("rate limit", ignoreCase = true)) {
                SourceState.RateLimited(wait)
            } else {
                SourceState.NoAccess
            }
            404, 410 -> SourceState.Removed
            409 -> SourceState.Failed(409, EMPTY_REPOSITORY)
            else -> SourceState.Failed(response.code)
        }
    }

    private fun parseJson(bytes: ByteArray): JsonElement? = try {
        json.parseToJsonElement(bytes.toString(Charsets.UTF_8))
    } catch (_: IllegalArgumentException) {
        null
    }

    private fun JsonObject.text(key: String): String? =
        (this[key] as? JsonPrimitive)?.contentOrNull?.takeIf { it.isNotBlank() }

    private fun JsonObject.flag(key: String): Boolean? = (this[key] as? JsonPrimitive)?.booleanOrNull

    private fun encodePath(path: String): String =
        path.split('/').joinToString("/") { URLEncoder.encode(it, "UTF-8").replace("+", "%20") }

    companion object {
        const val DEFAULT_BASE_URL = "https://api.github.com"
        /** O GitHub responde 409 quando o repositório ainda não tem nenhum commit. */
        const val EMPTY_REPOSITORY = "empty_repository"
        private const val PAGE_SIZE = 50
        private const val JSON_MAX_BYTES = 2 * 1024 * 1024
        private const val TREE_MAX_BYTES = 8 * 1024 * 1024
        private const val ERROR_MAX_BYTES = 16 * 1024
        private val SHA = Regex("^[0-9a-f]{40}([0-9a-f]{24})?$")
    }
}
