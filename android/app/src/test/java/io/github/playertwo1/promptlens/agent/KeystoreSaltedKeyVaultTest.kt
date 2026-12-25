package io.github.playertwo1.promptlens.agent

import io.github.playertwo1.promptlens.agent.anthropic.AnthropicAccount
import io.github.playertwo1.promptlens.agent.anthropic.KeystoreAnthropicKeyVault
import io.github.playertwo1.promptlens.agent.gemini.GeminiAccount
import io.github.playertwo1.promptlens.agent.gemini.KeystoreGeminiKeyVault
import java.io.File
import java.util.Base64
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.put
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

private class InMemoryVaultKeys : VaultKeys {
    private var key: SecretKey? = null

    override fun find(): SecretKey? = key

    override fun findOrCreate(): SecretKey =
        key ?: KeyGenerator.getInstance("AES").apply { init(256) }.generateKey().also { key = it }
}

private data class SampleAccount(
    val id: String,
    val suffix: String,
    val organization: String? = null,
)

class KeystoreSaltedKeyVaultTest {
    @get:Rule
    val temp = TemporaryFolder()

    private val keys = InMemoryVaultKeys()

    private fun sampleVault(file: File = File(temp.root, "sample_vault.bin")) = KeystoreSaltedKeyVault(
        file = file,
        keys = keys,
        aad = "promptlens.sample.vault|v1",
        label = "cofre de teste",
        accountId = SampleAccount::id,
        encodeAccount = { account ->
            put("id", account.id)
            put("suffix", account.suffix)
            put("organization", account.organization)
        },
        decodeAccount = { obj ->
            SampleAccount(obj.str("id"), obj.str("suffix"), obj.optStr("organization"))
        },
        dispatcher = Dispatchers.IO,
    )

    @Test
    fun `save accounts key and update replace existing entry`() = runBlocking {
        val file = File(temp.root, "sample_vault.bin")
        val vault = sampleVault(file)

        assertTrue(vault.accounts().isEmpty())
        assertNull(vault.key("acc-1"))

        val first = SampleAccount("acc-1", "1111", "org-a")
        val second = SampleAccount("acc-2", "2222", null)
        vault.save(first, "chave-teste-1")
        vault.save(second, "chave-teste-2")

        assertEquals(listOf(first, second), vault.accounts())
        assertEquals("chave-teste-1", vault.key("acc-1"))
        assertEquals("chave-teste-2", vault.key("acc-2"))

        val updatedFirst = SampleAccount("acc-1", "9999", "org-b")
        vault.save(updatedFirst, "chave-teste-1-nova")

        val reloaded = sampleVault(file)
        assertEquals(listOf(second, updatedFirst), reloaded.accounts())
        assertEquals("chave-teste-1-nova", reloaded.key("acc-1"))
        assertEquals("chave-teste-2", reloaded.key("acc-2"))
    }

    @Test
    fun `delete on empty vault does not create file and delete preserves other entries and salt`() = runBlocking {
        val file = File(temp.root, "delete_vault.bin")
        val vault = sampleVault(file)

        vault.delete("inexistente")
        assertFalse(file.exists())

        val first = SampleAccount("acc-1", "1111")
        val second = SampleAccount("acc-2", "2222")
        vault.save(first, "chave-teste-1")
        vault.save(second, "chave-teste-2")
        val originalSalt = vault.salt()

        vault.delete("acc-1")

        assertTrue(file.exists())
        assertEquals(listOf(second), vault.accounts())
        assertNull(vault.key("acc-1"))
        assertEquals("chave-teste-2", vault.key("acc-2"))
        assertArrayEquals(originalSalt, vault.salt())
    }

    @Test
    fun `salt is 32 bytes and persists across saves deletes and reloads`() = runBlocking {
        val file = File(temp.root, "salt_vault.bin")
        val vault = sampleVault(file)

        val createdSalt = vault.salt()
        assertEquals(32, createdSalt.size)
        assertTrue(file.exists())

        vault.save(SampleAccount("acc-1", "1111"), "chave-teste-1")
        assertArrayEquals(createdSalt, vault.salt())

        vault.delete("acc-1")
        assertTrue(vault.accounts().isEmpty())
        assertArrayEquals(createdSalt, vault.salt())

        val reloaded = sampleVault(file)
        assertArrayEquals(createdSalt, reloaded.salt())
    }

    @Test
    fun `anthropic vault preserves organization field and v1 wire format`() = runBlocking {
        val vault = KeystoreAnthropicKeyVault(temp.root, keys, Dispatchers.IO)
        val withOrg = AnthropicAccount("anth-1", "AAAA", "org-sintetica")
        val withoutOrg = AnthropicAccount("anth-2", "BBBB", null)

        vault.save(withOrg, "chave-anthropic-1")
        vault.save(withoutOrg, "chave-anthropic-2")
        val salt = vault.salt()

        val reloaded = KeystoreAnthropicKeyVault(temp.root, keys, Dispatchers.IO)
        assertEquals(listOf(withOrg, withoutOrg), reloaded.accounts())
        assertEquals("chave-anthropic-1", reloaded.key("anth-1"))
        assertEquals("chave-anthropic-2", reloaded.key("anth-2"))
        assertEquals("org-sintetica", reloaded.accounts().first().organizationId)
        assertNull(reloaded.accounts().last().organizationId)
        assertArrayEquals(salt, reloaded.salt())

        val rawStore = KeystoreBlobStore(
            file = File(temp.root, "anthropic_vault.bin"),
            keys = keys,
            aad = "promptlens.anthropic.vault|v1",
            label = "cofre da API Anthropic",
            encode = { it },
            decode = { it },
            dispatcher = Dispatchers.IO,
        )
        val rawJson = rawStore.read()
        assertTrue(rawJson != null && rawJson.contains(""""v":1"""))
        assertTrue(rawJson!!.contains(""""organization":"org-sintetica""""))
        assertTrue(rawJson.contains(""""organization":null"""))
    }

    @Test
    fun `gemini vault round trips accounts keys and salt`() = runBlocking {
        val vault = KeystoreGeminiKeyVault(temp.root, keys, Dispatchers.IO)
        val account = GeminiAccount("gem-1", "CCCC")

        vault.save(account, "chave-gemini-1")
        val salt = vault.salt()

        val reloaded = KeystoreGeminiKeyVault(temp.root, keys, Dispatchers.IO)
        assertEquals(listOf(account), reloaded.accounts())
        assertEquals("chave-gemini-1", reloaded.key("gem-1"))
        assertArrayEquals(salt, reloaded.salt())
    }

    @Test
    fun `unknown vault version is rejected`() = runBlocking {
        val file = File(temp.root, "bad_version_vault.bin")
        val rawStore = KeystoreBlobStore(
            file = file,
            keys = keys,
            aad = "promptlens.sample.vault|v1",
            label = "cofre de teste",
            encode = { it },
            decode = { it },
            dispatcher = Dispatchers.IO,
        )
        val encodedSalt = Base64.getEncoder().encodeToString(ByteArray(32) { 7 })
        rawStore.update {
            """{"v":2,"salt":"$encodedSalt","accounts":[{"id":"acc-1","suffix":"1111","organization":null,"key":"chave-v2"}]}"""
        }

        val vault = sampleVault(file)
        assertTrue(vault.accounts().isEmpty())
        assertNull(vault.key("acc-1"))
    }
}
