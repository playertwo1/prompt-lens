package io.github.playertwo1.promptlens.github

import java.io.File
import java.io.IOException

/**
 * Cache privado e isolado por conta GitHub e repositório:
 * `filesDir/github_cache/<account>/<owner>_<repo>/`
 * Baixa apenas os arquivos necessários (sob demanda) e nunca envia o repositório inteiro ao provedor de IA.
 */
class GitHubProjectCache(
    private val baseDir: File,
) {
    fun repoDir(accountLogin: String, owner: String, repo: String): File {
        val safeAccount = sanitizeSegment(accountLogin)
        val safeRepo = "${sanitizeSegment(owner)}_${sanitizeSegment(repo)}"
        return File(File(baseDir, safeAccount), safeRepo)
    }

    fun writeFile(
        accountLogin: String,
        owner: String,
        repo: String,
        relativePath: String,
        content: String,
    ): File {
        val root = repoDir(accountLogin, owner, repo).canonicalFile
        val target = File(root, relativePath).canonicalFile
        require(target.path.startsWith(root.path + File.separator) || target == root) {
            "Invalid relative path: $relativePath"
        }
        val parent = target.parentFile
        if (parent != null && !(parent.isDirectory || parent.mkdirs() || parent.isDirectory)) {
            throw IOException("Failed to create cache directory: ${parent.path}")
        }
        target.writeText(content, Charsets.UTF_8)
        return target
    }

    fun readFile(accountLogin: String, owner: String, repo: String, relativePath: String): String? {
        val root = repoDir(accountLogin, owner, repo).canonicalFile
        val target = File(root, relativePath).canonicalFile
        if (!target.path.startsWith(root.path + File.separator) || !target.isFile) return null
        return target.readText(Charsets.UTF_8)
    }

    fun listCachedFiles(accountLogin: String, owner: String, repo: String): List<String> {
        val root = repoDir(accountLogin, owner, repo)
        if (!root.exists()) return emptyList()
        return root.walkTopDown()
            .filter { it.isFile }
            .map { it.relativeTo(root).path.replace(File.separatorChar, '/') }
            .sorted()
            .toList()
    }

    fun clearAccount(accountLogin: String) {
        File(baseDir, sanitizeSegment(accountLogin)).deleteRecursively()
    }

    /**
     * Constrói o contexto enxuto para o provedor de IA contendo apenas os arquivos selecionados,
     * nunca o repositório inteiro.
     */
    fun buildSelectivePromptContext(
        context: GitHubProjectContext,
        selectedPaths: List<String>,
        maxTotalBytes: Int = DEFAULT_MAX_CONTEXT_BYTES,
    ): String = buildString {
        appendLine("GitHub Origin: ${context.originLabel()}")
        var remaining = maxTotalBytes
        for (path in selectedPaths.distinct()) {
            val content = context.cachedFiles[path]
                ?: readFile(context.accountLogin, context.owner, context.repo, path)
                ?: continue
            val bytes = content.toByteArray(Charsets.UTF_8).size
            if (bytes > remaining) break
            remaining -= bytes
            appendLine("--- FILE: $path ---")
            appendLine(content)
        }
    }

    private fun sanitizeSegment(raw: String): String =
        raw.replace(Regex("[^A-Za-z0-9._-]"), "_").ifBlank { "unknown" }

    companion object {
        const val DEFAULT_MAX_CONTEXT_BYTES = 64 * 1024
    }
}
