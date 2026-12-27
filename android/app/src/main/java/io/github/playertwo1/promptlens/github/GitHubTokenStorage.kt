package io.github.playertwo1.promptlens.github

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Armazenamento seguro de token GitHub (separado das contas de IA).
 */
interface GitHubTokenStorage {
    fun saveToken(accountLogin: String, token: String)
    fun loadToken(accountLogin: String): String?
    fun clearToken(accountLogin: String)
    fun clearAll()
    fun saveAccount(account: GitHubAccount) {}
    fun loadAccount(): GitHubAccount? = null
    fun clearAccount() {}
}

/**
 * Implementação em memória para testes JVM.
 */
class InMemoryGitHubTokenStorage : GitHubTokenStorage {
    private val tokens = mutableMapOf<String, String>()
    private var activeAccount: GitHubAccount? = null

    override fun saveToken(accountLogin: String, token: String) {
        tokens[accountLogin] = token
    }

    override fun loadToken(accountLogin: String): String? = tokens[accountLogin]

    override fun clearToken(accountLogin: String) {
        tokens.remove(accountLogin)
    }

    override fun clearAll() {
        tokens.clear()
        activeAccount = null
    }

    override fun saveAccount(account: GitHubAccount) {
        activeAccount = account
    }

    override fun loadAccount(): GitHubAccount? = activeAccount

    override fun clearAccount() {
        activeAccount = null
    }
}

/**
 * Armazena tokens GitHub criptografados via Android Keystore (AES/GCM/NoPadding).
 * Nunca armazena client_secret nem compartilha credenciais com provedores de IA.
 */
class KeystoreGitHubTokenStorage(
    context: Context,
) : GitHubTokenStorage {
    private val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    override fun saveToken(accountLogin: String, token: String) {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, getOrCreateSecretKey())
        val iv = cipher.iv
        val encrypted = cipher.doFinal(token.toByteArray(Charsets.UTF_8))
        val encoded = Base64.encodeToString(iv, Base64.NO_WRAP) + ":" +
            Base64.encodeToString(encrypted, Base64.NO_WRAP)
        prefs.edit().putString(keyFor(accountLogin), encoded).apply()
    }

    override fun loadToken(accountLogin: String): String? {
        val raw = prefs.getString(keyFor(accountLogin), null) ?: return null
        val parts = raw.split(':')
        if (parts.size != 2) return null
        return runCatching {
            val iv = Base64.decode(parts[0], Base64.NO_WRAP)
            val encrypted = Base64.decode(parts[1], Base64.NO_WRAP)
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, getOrCreateSecretKey(), GCMParameterSpec(128, iv))
            String(cipher.doFinal(encrypted), Charsets.UTF_8)
        }.getOrNull()
    }

    override fun clearToken(accountLogin: String) {
        prefs.edit().remove(keyFor(accountLogin)).apply()
    }

    override fun clearAll() {
        prefs.edit().clear().apply()
    }

    override fun saveAccount(account: GitHubAccount) {
        val payload = buildJsonObject {
            account.id?.let { put("id", it) }
            put("login", account.login)
            account.name?.let { put("name", it) }
            account.avatarUrl?.let { put("avatarUrl", it) }
            put("scopes", JsonArray(account.scopes.map { JsonPrimitive(it) }))
            put("authMethod", account.authMethod.name)
        }
        prefs.edit().putString(ACTIVE_ACCOUNT_KEY, payload.toString()).apply()
    }

    override fun loadAccount(): GitHubAccount? {
        val raw = prefs.getString(ACTIVE_ACCOUNT_KEY, null) ?: return null
        return runCatching {
            val obj = Json.parseToJsonElement(raw).jsonObject
            val login = obj["login"]?.jsonPrimitive?.content?.takeIf { it.isNotBlank() }
                ?: return null
            val name = obj["name"]?.jsonPrimitive?.content?.takeIf { it.isNotBlank() && it != "null" }
            val avatarUrl = obj["avatarUrl"]?.jsonPrimitive?.content?.takeIf { it.isNotBlank() && it != "null" }
            val scopes = obj["scopes"]?.jsonArray?.mapNotNull { el ->
                el.jsonPrimitive.content.takeIf { it.isNotBlank() }
            }.orEmpty()
            val authMethod = obj["authMethod"]?.jsonPrimitive?.content?.let { method ->
                GitHubAuthMethod.entries.firstOrNull { it.name == method }
            } ?: GitHubAuthMethod.PERSONAL_ACCESS_TOKEN
            GitHubAccount(
                id = obj["id"]?.jsonPrimitive?.longOrNull,
                login = login,
                name = name,
                avatarUrl = avatarUrl,
                scopes = scopes,
                authMethod = authMethod,
            )
        }.getOrNull()
    }

    override fun clearAccount() {
        prefs.edit().remove(ACTIVE_ACCOUNT_KEY).apply()
    }

    private fun keyFor(accountLogin: String): String = "gh_token_${accountLogin.lowercase()}"

    private fun getOrCreateSecretKey(): SecretKey {
        val keyStore = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        val existing = keyStore.getKey(KEY_ALIAS, null) as? SecretKey
        if (existing != null) return existing

        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE)
        val spec = KeyGenParameterSpec.Builder(
            KEY_ALIAS,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
        )
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        generator.init(spec)
        return generator.generateKey()
    }

    private companion object {
        const val ANDROID_KEYSTORE = "AndroidKeyStore"
        const val KEY_ALIAS = "promptlens_github_token_aes"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val PREFS_NAME = "promptlens_github_keystore_prefs"
        const val ACTIVE_ACCOUNT_KEY = "gh_active_account"
    }
}
