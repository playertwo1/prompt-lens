package io.github.playertwo1.promptlens.agent.claude

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.ProviderException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put

/** Chave do cofre Claude no AndroidKeyStore. Não exportável, sem biometria. */
internal interface ClaudeVaultKeys {
    fun find(): SecretKey?
    fun findOrCreate(): SecretKey
}

internal object AndroidClaudeVaultKeys : ClaudeVaultKeys {
    private const val ALIAS = "promptlens_claude_vault_v1"
    private const val ANDROID_KEYSTORE = "AndroidKeyStore"
    private const val KEY_BITS = 256

    override fun find(): SecretKey? {
        val store = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        return store.getKey(ALIAS, null) as? SecretKey
    }

    override fun findOrCreate(): SecretKey {
        find()?.let { return it }
        val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(KEY_BITS)
            .setRandomizedEncryptionRequired(true)
            .build()
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE)
        generator.init(spec)
        return generator.generateKey()
    }
}

/**
 * Cofre de contas do Claude em [dir] (`noBackupFilesDir`), cifrado com Android Keystore AES-256-GCM.
 */
class KeystoreClaudeVault internal constructor(
    private val dir: File,
    private val keys: ClaudeVaultKeys,
    private val dispatcher: CoroutineDispatcher = Dispatchers.IO,
) : ClaudeVault {
    constructor(dir: File) : this(dir, AndroidClaudeVaultKeys)

    private val mutex = Mutex()
    private val vaultFile = File(dir, VAULT_FILE)

    override suspend fun accounts(): List<ClaudeAccount> = mutex.withLock {
        withContext(dispatcher) {
            (readState() as? VaultState.Ok)?.entries?.map { it.account }.orEmpty()
        }
    }

    override suspend fun accountSnapshots(): List<ClaudeAccountSnapshot> = mutex.withLock {
        withContext(dispatcher) {
            (readState() as? VaultState.Ok)?.entries?.map {
                ClaudeAccountSnapshot(account = it.account, hasTokens = it.tokens != null)
            }.orEmpty()
        }
    }

    override suspend fun load(accountId: String): ClaudeTokens? = mutex.withLock {
        withContext(dispatcher) {
            (readState() as? VaultState.Ok)?.entries?.firstOrNull { it.account.id == accountId }?.tokens
        }
    }

    override suspend fun loadEntry(accountId: String): ClaudeAccountEntry? = mutex.withLock {
        withContext(dispatcher) {
            (readState() as? VaultState.Ok)?.entries?.firstOrNull { it.account.id == accountId }?.let {
                ClaudeAccountEntry(account = it.account, tokens = it.tokens)
            }
        }
    }

    override suspend fun save(account: ClaudeAccount, tokens: ClaudeTokens) = mutex.withLock {
        withContext(dispatcher) {
            val current = (readState() as? VaultState.Ok)?.entries.orEmpty()
            val next = current.filterNot { it.account.id == account.id } + Entry(account, tokens)
            writeEntries(next)
        }
    }

    override suspend fun delete(accountId: String) = mutex.withLock {
        withContext(dispatcher) {
            val state = readState() as? VaultState.Ok ?: return@withContext
            writeEntries(state.entries.filterNot { it.account.id == accountId })
        }
    }

    private sealed interface VaultState {
        data object Absent : VaultState
        data object Corrupt : VaultState
        data class Ok(val entries: List<Entry>) : VaultState
    }

    internal data class Entry(val account: ClaudeAccount, val tokens: ClaudeTokens?)

    private fun readState(): VaultState {
        if (!vaultFile.exists()) return VaultState.Absent
        val blob = try {
            vaultFile.readBytes()
        } catch (failure: IOException) {
            throw IOException("cofre do Claude não pôde ser lido", failure)
        }
        if (blob.size <= HEADER_BYTES || blob[0] != FORMAT_VERSION) return VaultState.Corrupt
        val key = findKey() ?: return VaultState.Corrupt
        return try {
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, blob.copyOfRange(1, HEADER_BYTES)))
            cipher.updateAAD(AAD)
            val plain = cipher.doFinal(blob.copyOfRange(HEADER_BYTES, blob.size))
            VaultState.Ok(decode(plain.toString(Charsets.UTF_8)))
        } catch (failure: ProviderException) {
            throw IOException("Keystore indisponível para ler o cofre do Claude", failure)
        } catch (failure: GeneralSecurityException) {
            VaultState.Corrupt
        } catch (failure: RuntimeException) {
            VaultState.Corrupt
        }
    }

    private fun findKey(): SecretKey? = try {
        keys.find()
    } catch (failure: GeneralSecurityException) {
        throw IOException("Keystore indisponível para ler o cofre do Claude", failure)
    } catch (failure: ProviderException) {
        throw IOException("Keystore indisponível para ler o cofre do Claude", failure)
    }

    private fun writeEntries(entries: List<Entry>) {
        writeAtomically(vaultFile, encrypt(entries))
    }

    private fun encrypt(entries: List<Entry>): ByteArray = try {
        val key = keys.findOrCreate()
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, key)
        cipher.updateAAD(AAD)
        val iv = cipher.iv
        val cipherText = cipher.doFinal(encode(entries).toByteArray(Charsets.UTF_8))
        val blob = ByteArray(HEADER_BYTES + cipherText.size)
        blob[0] = FORMAT_VERSION
        System.arraycopy(iv, 0, blob, 1, iv.size)
        System.arraycopy(cipherText, 0, blob, HEADER_BYTES, cipherText.size)
        blob
    } catch (failure: GeneralSecurityException) {
        throw IOException("cofre do Claude não pôde ser cifrado", failure)
    } catch (failure: ProviderException) {
        throw IOException("cofre do Claude não pôde ser cifrado", failure)
    }

    private fun writeAtomically(target: File, bytes: ByteArray) {
        dir.mkdirs()
        val temp = File(dir, "${target.name}.tmp")
        FileOutputStream(temp).use { out ->
            out.write(bytes)
            out.flush()
            out.fd.sync()
        }
        Files.move(temp.toPath(), target.toPath(), StandardCopyOption.ATOMIC_MOVE)
    }

    private companion object {
        const val VAULT_FILE = "claude_vault.bin"
        const val FORMAT_VERSION: Byte = 1
        const val IV_BYTES = 12
        const val HEADER_BYTES = 1 + IV_BYTES
        const val TAG_BITS = 128
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        val AAD = "promptlens.claude.vault|v1".toByteArray(Charsets.UTF_8)
        val JSON = Json { ignoreUnknownKeys = true }

        private fun encode(entries: List<Entry>): String = buildJsonObject {
            put("v", 1)
            put("accounts", buildJsonArray {
                entries.forEach { entry ->
                    add(buildJsonObject {
                        put("id", entry.account.id)
                        put("email", entry.account.email?.let { JsonPrimitive(it) } ?: JsonNull)
                        put("displayName", entry.account.displayName?.let { JsonPrimitive(it) } ?: JsonNull)
                        entry.tokens?.let { t ->
                            put("tokens", buildJsonObject {
                                put("accessToken", t.accessToken)
                                put("refreshToken", t.refreshToken)
                                put("expiresAtMs", t.expiresAtMs)
                            })
                        }
                    })
                }
            })
        }.toString()

        private fun decode(text: String): List<Entry> {
            val root = JSON.parseToJsonElement(text).jsonObject
            require(root["v"]?.jsonPrimitive?.longOrNull == 1L) { "versão do cofre desconhecida" }
            val array: JsonArray = root["accounts"]?.jsonArray ?: return emptyList()
            return array.map { element ->
                val obj: JsonObject = element.jsonObject
                val account = ClaudeAccount(
                    id = obj.str("id"),
                    email = obj.optStr("email"),
                    displayName = obj.optStr("displayName"),
                )
                val tokens = obj["tokens"]?.takeUnless { it is JsonNull }?.jsonObject?.let { t ->
                    ClaudeTokens(
                        accessToken = t.str("accessToken"),
                        refreshToken = t.str("refreshToken"),
                        expiresAtMs = t["expiresAtMs"]!!.jsonPrimitive.longOrNull ?: error("expiresAtMs inválido"),
                    )
                }
                Entry(account, tokens)
            }
        }

        private fun JsonObject.str(key: String): String = this[key]!!.jsonPrimitive.content
        private fun JsonObject.optStr(key: String): String? =
            this[key]?.takeUnless { it is JsonNull }?.jsonPrimitive?.content
    }
}
