package io.github.playertwo1.promptlens.sources

import io.github.playertwo1.promptlens.agent.AndroidVaultKeys
import io.github.playertwo1.promptlens.agent.VaultKeys
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.ProviderException
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec

/** Cifra das cópias locais de fontes: AES-256-GCM com chave do AndroidKeyStore e IV novo a cada gravação. */
class KeystoreSourceCipher internal constructor(private val keys: VaultKeys) : SourceCipher {
    constructor() : this(AndroidVaultKeys(KEY_ALIAS))

    override fun seal(plain: ByteArray): ByteArray = try {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, keys.findOrCreate())
        cipher.updateAAD(AAD)
        cipher.iv + cipher.doFinal(plain)
    } catch (failure: ProviderException) {
        throw IOException("Keystore indisponível para cifrar a cópia", failure)
    }

    override fun open(sealed: ByteArray): ByteArray {
        val key = keys.find() ?: throw GeneralSecurityException("chave das cópias ausente")
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, sealed, 0, IV_BYTES))
        cipher.updateAAD(AAD)
        return cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES)
    }

    private companion object {
        const val KEY_ALIAS = "promptlens_source_cache_v1"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val IV_BYTES = 12
        const val TAG_BITS = 128
        val AAD = "promptlens.sources.cache|v1".toByteArray()
    }
}
