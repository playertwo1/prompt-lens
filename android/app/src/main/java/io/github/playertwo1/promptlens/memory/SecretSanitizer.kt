package io.github.playertwo1.promptlens.memory

object SecretSanitizer {
    private val bearerRegex = Regex("""(?i)\bBearer\s+[A-Za-z0-9\-._~+/]+=*""")
    private val tokenPrefixRegex = Regex("""\b(?:sk-[A-Za-z0-9]{16,}|ghp_[A-Za-z0-9]{20,}|gho_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|AIza[0-9A-Za-z\-_]{20,})""")
    private val keyValueRegex = Regex("""(?i)\b(api_key|apikey|token|secret|password|passwd|authorization)\s*[:=]\s*["']?([^\s"',}]+)["']?""")

    fun sanitize(input: String): String {
        if (input.isEmpty()) return input
        var result = bearerRegex.replace(input, "Bearer [REDACTED]")
        result = tokenPrefixRegex.replace(result, "[REDACTED]")
        result = keyValueRegex.replace(result) { match ->
            "${match.groupValues[1]}=[REDACTED]"
        }
        return result
    }
}
