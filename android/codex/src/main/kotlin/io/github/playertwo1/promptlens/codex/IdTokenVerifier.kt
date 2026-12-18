package io.github.playertwo1.promptlens.codex

import java.math.BigInteger
import java.security.KeyFactory
import java.security.Signature
import java.security.GeneralSecurityException
import java.security.interfaces.RSAPublicKey
import java.security.spec.RSAPublicKeySpec
import java.util.Base64
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull

internal data class IdTokenClaims(
    val issuer: String,
    val subject: String,
    val email: String?,
    val name: String?,
)

/** Valida id_token: RS256 pela JWKS, iss, aud (client_id), exp com folga, iat e nonce. */
internal class IdTokenVerifier(
    private val transport: CodexTransport,
    private val endpoints: CodexEndpoints,
    private val clock: CodexClock,
) {
    suspend fun verify(idToken: String, clientId: String, expectedNonce: String): IdTokenClaims {
        val parts = idToken.split('.')
        if (parts.size != 3) protocol("id_token malformado")
        val header = decodeObject(parts[0])
        if (header.str("alg") != "RS256") protocol("algoritmo de id_token recusado")
        val kid = header.str("kid")
        val keys = transport.jwks()
        val key = selectKey(keys, kid) ?: protocol("chave de assinatura não encontrada")
        verifySignature(parts, key)

        val claims = decodeObject(parts[1])
        if (claims.str("iss") != endpoints.issuer) protocol("issuer do id_token inválido")
        if (!audienceMatches(claims["aud"], clientId)) protocol("audience do id_token inválida")
        val nowSec = clock.nowMs() / 1000
        val exp = claims.long("exp") ?: protocol("id_token sem exp")
        if (nowSec > exp + CodexContract.CLOCK_LEEWAY_SEC) protocol("id_token expirado")
        claims.long("iat")?.let { iat ->
            if (iat > nowSec + CodexContract.CLOCK_LEEWAY_SEC) protocol("id_token com iat no futuro")
        }
        val nonce = claims.str("nonce") ?: protocol("id_token sem nonce")
        if (!Crypto.equalsConstantTime(nonce, expectedNonce)) protocol("nonce do id_token inválido")
        val subject = claims.str("sub")?.takeIf { it.isNotEmpty() } ?: protocol("id_token sem sub")
        return IdTokenClaims(
            issuer = endpoints.issuer,
            subject = subject,
            email = claims.str("email"),
            name = claims.str("name"),
        )
    }

    private fun decodeObject(segment: String): JsonObject {
        val bytes = try {
            Base64.getUrlDecoder().decode(segment)
        } catch (e: IllegalArgumentException) {
            protocol("id_token malformado")
        }
        return parseJsonObject(bytes.toString(Charsets.UTF_8))
    }

    private fun selectKey(keys: JsonArray, kid: String?): RSAPublicKey? {
        for (element in keys) {
            val key = element as? JsonObject ?: continue
            if (key.str("kty") != "RSA") continue
            if (kid != null && key.str("kid") != kid) continue
            val n = key.str("n") ?: continue
            val e = key.str("e") ?: continue
            return try {
                KeyFactory.getInstance("RSA").generatePublic(
                    RSAPublicKeySpec(
                        BigInteger(1, Base64.getUrlDecoder().decode(n)),
                        BigInteger(1, Base64.getUrlDecoder().decode(e)),
                    ),
                ) as RSAPublicKey
            } catch (ex: GeneralSecurityException) {
                null
            } catch (ex: IllegalArgumentException) {
                null
            }
        }
        return null
    }

    private fun verifySignature(parts: List<String>, key: RSAPublicKey) {
        val signature = try {
            Base64.getUrlDecoder().decode(parts[2])
        } catch (e: IllegalArgumentException) {
            protocol("assinatura de id_token malformada")
        }
        val ok = try {
            Signature.getInstance("SHA256withRSA").run {
                initVerify(key)
                update("${parts[0]}.${parts[1]}".toByteArray(Charsets.US_ASCII))
                verify(signature)
            }
        } catch (e: GeneralSecurityException) {
            false
        }
        if (!ok) protocol("assinatura de id_token inválida")
    }

    private fun audienceMatches(aud: kotlinx.serialization.json.JsonElement?, clientId: String): Boolean =
        when (aud) {
            is JsonPrimitive -> aud.isString && aud.contentOrNull == clientId
            is JsonArray -> aud.any { it is JsonPrimitive && it.isString && it.contentOrNull == clientId }
            else -> false
        }
}
