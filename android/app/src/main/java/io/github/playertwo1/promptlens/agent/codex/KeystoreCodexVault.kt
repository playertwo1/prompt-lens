package io.github.playertwo1.promptlens.agent.codex

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import io.github.playertwo1.promptlens.codex.CodexAccount
import io.github.playertwo1.promptlens.codex.CodexAccountEntry
import io.github.playertwo1.promptlens.codex.CodexAccountSnapshot
import io.github.playertwo1.promptlens.codex.CodexTokens
import io.github.playertwo1.promptlens.codex.CodexVault
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.ProviderException
import java.security.SecureRandom
import java.util.UUID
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

/** Chave do cofre no AndroidKeyStore. Não exportável, sem biometria. Só a leitura e gravação do cofre a usam. */
internal interface VaultKeys {
    /** Chave existente, ou nula se ela não existe. */
    fun find(): SecretKey?

    /** Chave existente ou nova. Usado só na gravação. */
    fun findOrCreate(): SecretKey
}

/** Implementação real no AndroidKeyStore. Testes instrumentados usam esta mesma classe. */
internal object AndroidVaultKeys : VaultKeys {
    private const val ALIAS = "promptlens.codex.vault.v1"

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

    private const val ANDROID_KEYSTORE = "AndroidKeyStore"
    private const val KEY_BITS = 256
}

/**
 * Cofre de contas do Codex. Um blob cifrado em [dir] (noBackupFilesDir), com AES-256-GCM, IV novo a cada
 * gravação e AAD com a versão do formato. O e-mail e os tokens ficam só dentro do blob; o identificador do
 * host fica num arquivo separado, sem segredo.
 *
 * Só corrupção real (versão desconhecida, tag GCM inválido, JSON ilegível) e chave perdida (não existe mais no
 * Keystore) contam como vazio: nesses casos o cofre se comporta como vazio e a próxima gravação substitui o
 * conteúdo. Qualquer outra falha (erro de E/S na leitura ou gravação, Keystore indisponível) vira
 * [IOException] e propaga: nada é apagado nem regravado por erro transitório.
 */
class KeystoreCodexVault internal constructor(
    private val dir: File,
    private val keys: VaultKeys,
    private val dispatcher: CoroutineDispatcher = Dispatchers.IO,
) : CodexVault {
    constructor(dir: File) : this(dir, AndroidVaultKeys)

    private val mutex = Mutex()
    private val vaultFile = File(dir, VAULT_FILE)
    private val hostFile = File(dir, HOST_FILE)

    override suspend fun load(accountId: String): CodexTokens? = mutex.withLock {
        withContext(dispatcher) {
            (readState() as? VaultState.Ok)?.entries?.firstOrNull { it.account.id == accountId }?.tokens
        }
    }

    override suspend fun loadEntry(accountId: String): CodexAccountEntry? = mutex.withLock {
        withContext(dispatcher) {
            (readState() as? VaultState.Ok)?.entries?.firstOrNull { it.account.id == accountId }?.let {
                CodexAccountEntry(account = it.account, tokens = it.tokens)
            }
        }
    }

    override suspend fun save(account: CodexAccount, tokens: CodexTokens) = mutex.withLock {
        withContext(dispatcher) {
            val current = (readState() as? VaultState.Ok)?.entries.orEmpty()
            val next = current.filterNot { it.account.id == account.id } + Entry(account, tokens)
            writeEntries(next)
        }
    }

    override suspend fun clearTokens(accountId: String) = mutex.withLock {
        withContext(dispatcher) {
            val state = readState() as? VaultState.Ok ?: return@withContext
            writeEntries(state.entries.map { if (it.account.id == accountId) it.copy(tokens = null) else it })
        }
    }

    override suspend fun remove(accountId: String) = mutex.withLock {
        withContext(dispatcher) {
            val state = readState() as? VaultState.Ok ?: return@withContext
            writeEntries(state.entries.filterNot { it.account.id == accountId })
        }
    }

    override suspend fun accounts(): List<CodexAccount> = mutex.withLock {
        withContext(dispatcher) {
            (readState() as? VaultState.Ok)?.entries?.map { it.account }.orEmpty()
        }
    }

    override suspend fun accountSnapshots(): List<CodexAccountSnapshot> = mutex.withLock {
        withContext(dispatcher) {
            (readState() as? VaultState.Ok)?.entries?.map {
                CodexAccountSnapshot(account = it.account, hasTokens = it.tokens != null)
            }.orEmpty()
        }
    }

    override suspend fun hostId(): String = mutex.withLock {
        withContext(dispatcher) {
            val existing = runCatching { hostFile.readText().trim() }.getOrNull()
            if (existing != null && HOST_ID_REGEX.matches(existing)) return@withContext existing
            val created = "urn:uuid:${UUID.randomUUID()}"
            writeAtomically(hostFile, created.toByteArray(Charsets.UTF_8))
            created
        }
    }

    private sealed interface VaultState {
        data object Absent : VaultState
        data object Corrupt : VaultState
        data class Ok(val entries: List<Entry>) : VaultState
    }

    internal data class Entry(val account: CodexAccount, val tokens: CodexTokens?)

    private fun readState(): VaultState {
        if (!vaultFile.exists()) return VaultState.Absent
        // Erro de E/S na leitura propaga: não é corrupção, e uma gravação depois não pode apagar as outras contas.
        val blob = try {
            vaultFile.readBytes()
        } catch (failure: IOException) {
            throw IOException("cofre do Codex não pôde ser lido", failure)
        }
        if (blob.size <= HEADER_BYTES || blob[0] != FORMAT_VERSION) return VaultState.Corrupt
        val key = findKey() ?: return VaultState.Corrupt // chave perdida: vazio até a próxima gravação
        return try {
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, blob.copyOfRange(1, HEADER_BYTES)))
            cipher.updateAAD(AAD)
            val plain = cipher.doFinal(blob.copyOfRange(HEADER_BYTES, blob.size))
            VaultState.Ok(decode(plain.toString(Charsets.UTF_8)))
        } catch (failure: ProviderException) {
            throw IOException("Keystore indisponível para ler o cofre do Codex", failure)
        } catch (failure: GeneralSecurityException) {
            // Tag GCM inválido ou chave invalidada: corrupção real ou chave perdida.
            VaultState.Corrupt
        } catch (failure: RuntimeException) {
            // JSON inválido ou campos com tipo errado: tratado como corrompido, nada é apagado.
            VaultState.Corrupt
        }
    }

    /** Erro do Keystore ao buscar a chave é falha de E/S, não "chave perdida" (essa é a ausência da chave). */
    private fun findKey(): SecretKey? = try {
        keys.find()
    } catch (failure: GeneralSecurityException) {
        throw IOException("Keystore indisponível para ler o cofre do Codex", failure)
    } catch (failure: ProviderException) {
        throw IOException("Keystore indisponível para ler o cofre do Codex", failure)
    }

    private fun writeEntries(entries: List<Entry>) {
        writeAtomically(vaultFile, encrypt(entries))
    }

    /** Cifra o estado inteiro. Erro do Keystore ou do provedor de cifra vira [IOException] (sem regravar nada). */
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
        throw IOException("cofre do Codex não pôde ser cifrado", failure)
    } catch (failure: ProviderException) {
        throw IOException("cofre do Codex não pôde ser cifrado", failure)
    }

    /** Temporário no mesmo diretório, fsync e rename: o arquivo antigo fica íntegro até a troca. */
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
        const val VAULT_FILE = "codex-vault.bin"
        const val HOST_FILE = "codex-host.id"
        const val FORMAT_VERSION: Byte = 1
        const val IV_BYTES = 12
        const val HEADER_BYTES = 1 + IV_BYTES
        const val TAG_BITS = 128
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        val AAD = "promptlens.codex.vault|v1".toByteArray(Charsets.UTF_8)
        val HOST_ID_REGEX = Regex("urn:uuid:[0-9a-fA-F-]{36}")
        val JSON = Json { ignoreUnknownKeys = true }

        private fun encode(entries: List<Entry>): String = buildJsonObject {
            put("v", 1)
            put("accounts", buildJsonArray {
                entries.forEach { entry ->
                    add(buildJsonObject {
                        put("id", entry.account.id)
                        put("clientId", entry.account.clientId)
                        put("displayName", entry.account.displayName?.let { JsonPrimitive(it) } ?: JsonNull)
                        put("email", entry.account.email?.let { JsonPrimitive(it) } ?: JsonNull)
                        entry.tokens?.let { t ->
                            put("tokens", buildJsonObject {
                                put("access", t.access)
                                put("refresh", t.refresh)
                                put("idToken", t.idToken?.let { JsonPrimitive(it) } ?: JsonNull)
                                put("expiresAt", t.expiresAtEpochMs)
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
                val account = CodexAccount(
                    id = obj.str("id"),
                    clientId = obj.str("clientId"),
                    displayName = obj.optStr("displayName"),
                    email = obj.optStr("email"),
                )
                val tokens = obj["tokens"]?.takeUnless { it is JsonNull }?.jsonObject?.let { t ->
                    CodexTokens(
                        access = t.str("access"),
                        refresh = t.str("refresh"),
                        idToken = t.optStr("idToken"),
                        expiresAtEpochMs = t["expiresAt"]!!.jsonPrimitive.longOrNull ?: error("expiresAt inválido"),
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
