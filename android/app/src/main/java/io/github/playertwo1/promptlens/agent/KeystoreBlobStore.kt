package io.github.playertwo1.promptlens.agent

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.AccessDeniedException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.ProviderException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Chave do cofre no AndroidKeyStore. Não exportável, sem biometria. */
internal interface VaultKeys {
    fun find(): SecretKey?
    fun findOrCreate(): SecretKey
}

/** Implementação real no AndroidKeyStore parametrizada pelo alias. */
internal class AndroidVaultKeys(private val alias: String) : VaultKeys {
    override fun find(): SecretKey? {
        val store = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        return store.getKey(alias, null) as? SecretKey
    }

    override fun findOrCreate(): SecretKey {
        find()?.let { return it }
        val spec = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(KEY_BITS)
            .setRandomizedEncryptionRequired(true)
            .build()
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE)
        generator.init(spec)
        return generator.generateKey()
    }

    private companion object {
        const val ANDROID_KEYSTORE = "AndroidKeyStore"
        const val KEY_BITS = 256
    }
}

/**
 * Armazenamento cifrado em arquivo único com Android Keystore AES-256-GCM, IV novo a cada gravação,
 * AAD versionado e escrita atômica. Corrupção real ou chave perdida contam como vazio sem apagar o
 * arquivo; falhas de E/S ou Keystore indisponível propagam como [IOException].
 */
internal class KeystoreBlobStore<T : Any>(
    private val file: File,
    private val keys: VaultKeys,
    aad: String,
    private val label: String,
    private val encode: (T) -> String,
    private val decode: (String) -> T,
    private val dispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val cacheInMemory: Boolean = false,
) {
    private val mutex = Mutex()
    private val aadBytes = aad.toByteArray(Charsets.UTF_8)
    private var cached: State<T>? = null

    suspend fun read(): T? = mutex.withLock {
        if (cacheInMemory) cached?.let { return@withLock (it as? State.Ok)?.value }
        withContext(dispatcher) {
            val state = readState()
            if (cacheInMemory) cached = state
            (state as? State.Ok)?.value
        }
    }

    suspend fun update(transform: (T?) -> T) = mutex.withLock {
        withContext(dispatcher) {
            val current = (currentState() as? State.Ok)?.value
            val updated = transform(current)
            writeFileAtomically(file, encrypt(updated))
            if (cacheInMemory) cached = State.Ok(updated)
        }
    }

    suspend fun updateIfPresent(transform: (T) -> T) = mutex.withLock {
        withContext(dispatcher) {
            val state = currentState() as? State.Ok ?: return@withContext
            val updated = transform(state.value)
            writeFileAtomically(file, encrypt(updated))
            if (cacheInMemory) cached = State.Ok(updated)
        }
    }

    private fun currentState(): State<T> {
        if (cacheInMemory) cached?.let { return it }
        return readState().also { if (cacheInMemory) cached = it }
    }

    private sealed interface State<out T> {
        data object Absent : State<Nothing>
        data object Corrupt : State<Nothing>
        data class Ok<T>(val value: T) : State<T>
    }

    private fun readState(): State<T> {
        if (!file.exists()) return State.Absent
        val blob = try {
            file.readBytes()
        } catch (failure: IOException) {
            throw IOException("$label não pôde ser lido", failure)
        }
        if (blob.size <= HEADER_BYTES || blob[0] != FORMAT_VERSION) return State.Corrupt
        val key = findKey() ?: return State.Corrupt
        return try {
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, blob.copyOfRange(1, HEADER_BYTES)))
            cipher.updateAAD(aadBytes)
            val plain = cipher.doFinal(blob.copyOfRange(HEADER_BYTES, blob.size))
            State.Ok(decode(plain.toString(Charsets.UTF_8)))
        } catch (failure: ProviderException) {
            throw IOException("Keystore indisponível para ler o $label", failure)
        } catch (failure: GeneralSecurityException) {
            State.Corrupt
        } catch (failure: RuntimeException) {
            State.Corrupt
        }
    }

    private fun findKey(): SecretKey? = try {
        keys.find()
    } catch (failure: GeneralSecurityException) {
        throw IOException("Keystore indisponível para ler o $label", failure)
    } catch (failure: ProviderException) {
        throw IOException("Keystore indisponível para ler o $label", failure)
    }

    private fun encrypt(value: T): ByteArray = try {
        val key = keys.findOrCreate()
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, key)
        cipher.updateAAD(aadBytes)
        val iv = cipher.iv
        val cipherText = cipher.doFinal(encode(value).toByteArray(Charsets.UTF_8))
        ByteArray(HEADER_BYTES + cipherText.size).apply {
            this[0] = FORMAT_VERSION
            System.arraycopy(iv, 0, this, 1, iv.size)
            System.arraycopy(cipherText, 0, this, HEADER_BYTES, cipherText.size)
        }
    } catch (failure: GeneralSecurityException) {
        throw IOException("$label não pôde ser cifrado", failure)
    } catch (failure: ProviderException) {
        throw IOException("$label não pôde ser cifrado", failure)
    }

    private companion object {
        const val FORMAT_VERSION: Byte = 1
        const val IV_BYTES = 12
        const val HEADER_BYTES = 1 + IV_BYTES
        const val TAG_BITS = 128
        const val TRANSFORMATION = "AES/GCM/NoPadding"
    }
}

/** Temporário único no mesmo diretório, fsync e rename: o arquivo antigo fica íntegro até a troca. */
internal fun writeFileAtomically(target: File, bytes: ByteArray) {
    val parent = target.parentFile ?: error("arquivo alvo precisa de diretório pai")
    parent.mkdirs()
    val temp = Files.createTempFile(parent.toPath(), "${target.name}.", ".tmp").toFile()
    var moved = false
    try {
        FileOutputStream(temp).use { out ->
            out.write(bytes)
            out.flush()
            out.fd.sync()
        }
        moveAtomically(temp, target)
        moved = true
    } finally {
        if (!moved) temp.delete()
    }
}

private const val MOVE_MAX_ATTEMPTS = 8
private const val MOVE_INITIAL_BACKOFF_MS = 2L

/** Um rename por vez no processo: threads do app não disputam o destino entre si. */
private val MoveLock = Any()

private fun moveAtomically(temp: File, target: File) {
    var backoffMs = MOVE_INITIAL_BACKOFF_MS
    var attempt = 1
    while (true) {
        try {
            synchronized(MoveLock) {
                Files.move(
                    temp.toPath(),
                    target.toPath(),
                    StandardCopyOption.ATOMIC_MOVE,
                    StandardCopyOption.REPLACE_EXISTING,
                )
            }
            return
        } catch (err: AccessDeniedException) {
            if (target.isDirectory || attempt >= MOVE_MAX_ATTEMPTS) throw err
            Thread.sleep(backoffMs)
            backoffMs = (backoffMs * 2).coerceAtMost(20L)
            attempt++
        }
    }
}

private val VaultJson = Json { ignoreUnknownKeys = true }

internal fun <T> encodeVaultAccounts(entries: List<T>, encodeEntry: (T) -> JsonObject): String = buildJsonObject {
    put("v", 1)
    put("accounts", buildJsonArray { entries.forEach { add(encodeEntry(it)) } })
}.toString()

internal fun <T> decodeVaultAccounts(text: String, decodeEntry: (JsonObject) -> T): List<T> {
    val root = VaultJson.parseToJsonElement(text).jsonObject
    require(root["v"]?.jsonPrimitive?.longOrNull == 1L) { "versão do cofre desconhecida" }
    return root["accounts"]?.jsonArray?.map { decodeEntry(it.jsonObject) }.orEmpty()
}

internal fun JsonObject.str(key: String): String = this[key]!!.jsonPrimitive.content
internal fun JsonObject.optStr(key: String): String? = this[key]?.takeUnless { it is JsonNull }?.jsonPrimitive?.content
internal fun JsonObject.optObj(key: String): JsonObject? = this[key]?.takeUnless { it is JsonNull }?.jsonObject
internal fun JsonObject.reqLong(key: String): Long = this[key]!!.jsonPrimitive.longOrNull ?: error("$key inválido")
