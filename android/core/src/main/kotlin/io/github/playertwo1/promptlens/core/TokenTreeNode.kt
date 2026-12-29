package io.github.playertwo1.promptlens.core

/** Nó da árvore hierárquica de tokens por diretório e arquivo (`TokenTreeNode` do Rust). */
data class TokenTreeNode(
    val name: String,
    val path: String,
    val isDir: Boolean,
    val tokens: Int,
    val chars: Int = 0,
    val fileCount: Int = 0,
    val children: List<TokenTreeNode> = emptyList(),
)

private class MutableTreeNode(
    val name: String,
    val path: String,
    val isDir: Boolean,
    var directTokens: Int = 0,
    var directChars: Int = 0,
    var directFiles: Int = 0,
    val children: LinkedHashMap<String, MutableTreeNode> = LinkedHashMap(),
) {
    fun totalTokens(): Int = if (!isDir) {
        directTokens
    } else {
        directTokens + children.values.sumOf { it.totalTokens() }
    }

    fun totalChars(): Int = if (!isDir) {
        directChars
    } else {
        directChars + children.values.sumOf { it.totalChars() }
    }

    fun totalFiles(): Int = if (!isDir) {
        directFiles
    } else {
        directFiles + children.values.sumOf { it.totalFiles() }
    }

    fun toImmutable(minTokens: Int): TokenTreeNode? {
        val total = totalTokens()
        if (total < minTokens && path.isNotEmpty()) {
            return null
        }
        val keptChildren = children.values
            .mapNotNull { it.toImmutable(minTokens) }
            .sortedWith(compareByDescending<TokenTreeNode> { it.tokens }.thenBy { it.name })
        return TokenTreeNode(
            name = name,
            path = path,
            isDir = isDir,
            tokens = total,
            chars = totalChars(),
            fileCount = totalFiles(),
            children = keptChildren,
        )
    }
}

private fun normalizeNodePath(item: Item): String {
    val raw = item.label.trim().ifEmpty { item.id.trim() }
    val slashed = raw.replace('\\', '/')
    val stripped = when {
        slashed.startsWith("extra:") -> slashed.removePrefix("extra:")
        slashed.startsWith("file:") -> slashed.removePrefix("file:")
        slashed.startsWith("spec:") -> slashed.removePrefix("spec:")
        slashed.startsWith("rules:") -> slashed.removePrefix("rules:")
        else -> slashed
    }
    val cleaned = stripped.removePrefix("./").trimStart('/').trimEnd('/')
    return cleaned.ifEmpty { item.id }
}

/**
 * Constrói uma árvore hierárquica de diretórios e arquivos somando tokens BPE de baixo para cima,
 * aplicando [minTokens] para ocultar arquivos/pastas abaixo do limite.
 */
fun buildTokenTree(
    items: List<Item>,
    encoding: TokenEncoding = TokenEncoding.DEFAULT,
    minTokens: Int = 0,
): TokenTreeNode {
    val root = MutableTreeNode(name = "", path = "", isDir = true)
    for (item in items) {
        val tokens = countTokens(item.content, encoding)
        val chars = item.content.charCount()
        val normPath = normalizeNodePath(item)
        val segments = normPath.split('/').filter { it.isNotEmpty() }
        if (segments.isEmpty()) continue
        var current = root
        var accPath = ""
        for ((idx, seg) in segments.withIndex()) {
            val isLast = idx == segments.lastIndex
            accPath = if (accPath.isEmpty()) seg else "$accPath/$seg"
            if (isLast) {
                val leaf = current.children.getOrPut(seg) {
                    MutableTreeNode(name = seg, path = accPath, isDir = false)
                }
                leaf.directTokens += tokens
                leaf.directChars += chars
                leaf.directFiles += 1
            } else {
                val dir = current.children.getOrPut(seg) {
                    MutableTreeNode(name = seg, path = accPath, isDir = true)
                }
                current = dir
            }
        }
    }
    return root.toImmutable(minTokens) ?: TokenTreeNode(name = "", path = "", isDir = true, tokens = 0)
}
