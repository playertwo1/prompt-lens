package io.github.playertwo1.promptlens.core

import com.knuddels.jtokkit.Encodings
import com.knuddels.jtokkit.api.Encoding
import com.knuddels.jtokkit.api.EncodingType
import com.knuddels.jtokkit.api.IntArrayList
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import java.nio.charset.StandardCharsets
import java.security.MessageDigest
import java.util.Locale

/**
 * Codificação BPE suportada para contagem e orçamento de tokens (`TokenEncoding` do Rust).
 * Apenas `o200k_base` (padrão) e `cl100k_base` são carregadas sob demanda.
 */
enum class TokenEncoding(val wireName: String) {
    O200kBase("o200k_base"),
    Cl100kBase("cl100k_base"),
    ;

    companion object {
        val DEFAULT: TokenEncoding = O200kBase

        fun fromWireName(raw: String?): TokenEncoding = when (raw?.trim()?.lowercase(Locale.ROOT)) {
            "cl100k_base" -> Cl100kBase
            else -> O200kBase
        }
    }
}

private const val TOKEN_CACHE_CAPACITY = 2048

private val lazyRegistry by lazy { Encodings.newLazyEncodingRegistry() }
private val o200kEncoding: Encoding by lazy { lazyRegistry.getEncoding(EncodingType.O200K_BASE) }
private val cl100kEncoding: Encoding by lazy { lazyRegistry.getEncoding(EncodingType.CL100K_BASE) }

private val tokenCacheLock = Any()
private val tokenCache = object : LinkedHashMap<Pair<TokenEncoding, String>, Int>(TOKEN_CACHE_CAPACITY, 0.75f, true) {
    override fun removeEldestEntry(eldest: MutableMap.MutableEntry<Pair<TokenEncoding, String>, Int>?): Boolean = size > TOKEN_CACHE_CAPACITY
}

private fun encodingFor(encoding: TokenEncoding): Encoding = when (encoding) {
    TokenEncoding.O200kBase -> o200kEncoding
    TokenEncoding.Cl100kBase -> cl100kEncoding
}

private fun sha256Hex(text: String): String {
    val digest = MessageDigest.getInstance("SHA-256").digest(text.toByteArray(StandardCharsets.UTF_8))
    val chars = CharArray(digest.size * 2)
    val hex = "0123456789abcdef"
    for (i in digest.indices) {
        val b = digest[i].toInt() and 0xff
        chars[i * 2] = hex[b ushr 4]
        chars[i * 2 + 1] = hex[b and 0x0f]
    }
    return String(chars)
}

/** Conta tokens BPE exatos de [text] usando [encoding] (sem tokens especiais), com cache por hash. */
fun countTokens(text: String, encoding: TokenEncoding = TokenEncoding.DEFAULT): Int {
    if (text.isEmpty()) return 0
    val key = Pair(encoding, sha256Hex(text))
    synchronized(tokenCacheLock) {
        tokenCache[key]?.let { return it }
    }
    val count = encodingFor(encoding).countTokensOrdinary(text)
    synchronized(tokenCacheLock) {
        tokenCache[key] = count
    }
    return count
}

/** Conta tokens BPE usando a codificação padrão (`o200k_base`). */
fun countTokensDefault(text: String): Int = countTokens(text, TokenEncoding.DEFAULT)

/**
 * Trunca [text] para no máximo [maxTokens] tokens na codificação [encoding], garantindo corte
 * limpo em fronteira UTF-8 válida e `countTokens(saida, encoding) <= maxTokens`.
 */
fun truncateToTokens(text: String, maxTokens: Int, encoding: TokenEncoding = TokenEncoding.DEFAULT): String {
    if (maxTokens <= 0 || text.isEmpty()) return ""
    val enc = encodingFor(encoding)
    val ranks = enc.encodeOrdinary(text)
    if (ranks.size() <= maxTokens) return text

    var k = maxTokens
    while (k > 0) {
        val prefix = IntArrayList(k)
        for (i in 0 until k) {
            prefix.add(ranks.get(i))
        }
        val decoded = decodeStrictUtf8(enc.decodeBytes(prefix))
        if (decoded != null && countTokens(decoded, encoding) <= maxTokens) {
            return decoded
        }
        k--
    }
    return ""
}

private fun decodeStrictUtf8(bytes: ByteArray): String? = try {
    StandardCharsets.UTF_8
        .newDecoder()
        .onMalformedInput(CodingErrorAction.REPORT)
        .onUnmappableCharacter(CodingErrorAction.REPORT)
        .decode(ByteBuffer.wrap(bytes))
        .toString()
} catch (_: CharacterCodingException) {
    null
}
