package io.github.playertwo1.promptlens.tasks

/**
 * Sanitiza saídas de tarefas locais mascarando segredos e limitando tamanho (A8c.4).
 */
object TaskSanitizer {
    private val secretPatterns = listOf(
        Regex("""(sk-[A-Za-z0-9_-]{8,})"""),
        Regex("""(ghp_[A-Za-z0-9]{8,})"""),
        Regex("""(gho_[A-Za-z0-9]{8,})"""),
        Regex("""(Bearer\s+[A-Za-z0-9._-]{8,})""", RegexOption.IGNORE_CASE),
        Regex("""((?:token|api_key|apikey|password|secret)\s*[=:]\s*)([^\s,;]+)""", RegexOption.IGNORE_CASE),
    )

    fun sanitizeOutput(raw: String, maxChars: Int): String {
        var masked = raw
        for (pattern in secretPatterns) {
            masked = pattern.replace(masked) { match ->
                if (match.groupValues.size >= 3) {
                    "${match.groupValues[1]}[REDACTED]"
                } else {
                    "[REDACTED]"
                }
            }
        }
        return if (masked.length > maxChars && maxChars > 0) {
            masked.take(maxChars) + "\n...[truncado]"
        } else {
            masked
        }
    }
}
