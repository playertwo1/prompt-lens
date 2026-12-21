package io.github.playertwo1.promptlens.agent.claude

import io.github.playertwo1.promptlens.agent.VaultKeys
import io.github.playertwo1.promptlens.agent.assertEquals
import io.github.playertwo1.promptlens.agent.assertTrue
import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.security.KeyStoreException
import java.security.ProviderException
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import kotlinx.coroutines.runBlocking
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** Chave de teste no lugar do AndroidKeyStore. Mesmo algoritmo do cofre (AES-256-GCM). */
private class TestClaudeKeys : VaultKeys {
    var key: SecretKey? = null

    override fun find(): SecretKey? = key

    override fun findOrCreate(): SecretKey =
        key ?: KeyGenerator.getInstance("AES").apply { init(256) }.generateKey().also { key = it }
}

/** Chaves que falham como o Keystore real pode falhar (exceções de provedor ou de Keystore). */
private class BrokenClaudeKeys(
    private val findFailure: Throwable?,
    private val createFailure: Throwable?,
) : VaultKeys {
    override fun find(): SecretKey? {
        findFailure?.let { throw it }
        return null
    }

    override fun findOrCreate(): SecretKey {
        createFailure?.let { throw it }
        error("não deveria chegar aqui")
    }
}

private suspend fun expectIo(block: suspend () -> Unit) {
    try {
        block()
    } catch (expected: IOException) {
        return
    }
    throw AssertionError("esperava IOException")
}

class KeystoreClaudeVaultTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val accessToken = "claude-access-SEGREDO-123"
    private val refreshToken = "claude-refresh-SEGREDO-456"
    private val email = "claude@exemplo.invalido"

    private fun account(id: String = "conta-1", name: String? = "Ana", mail: String? = email) =
        ClaudeAccount(id = id, email = mail, displayName = name)

    private fun tokens(access: String = accessToken, refresh: String = refreshToken) =
        ClaudeTokens(accessToken = access, refreshToken = refresh, expiresAtMs = 1_900_000_000_000L)

    @Test
    fun savedAccountAndTokensComeBackAfterRecreatingTheVault() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val keys = TestClaudeKeys()
        KeystoreClaudeVault(dir, keys).save(account(), tokens())

        val reopened = KeystoreClaudeVault(dir, keys)

        assertEquals(listOf(account()), reopened.accounts())
        assertEquals(accessToken, reopened.load("conta-1")?.accessToken)
        assertEquals(refreshToken, reopened.load("conta-1")?.refreshToken)
        assertEquals(1_900_000_000_000L, reopened.load("conta-1")?.expiresAtMs)
    }

    @Test
    fun tokenAndEmailNeverAppearInClearInTheFile() = runBlocking {
        val dir = folder.newFolder("nobackup")
        KeystoreClaudeVault(dir, TestClaudeKeys()).save(account(), tokens())

        val bytes = File(dir, "claude_vault.bin").readBytes()
        val asText = String(bytes, Charsets.ISO_8859_1)

        assertTrue(!asText.contains(accessToken), "token de acesso em claro no arquivo")
        assertTrue(!asText.contains(refreshToken), "refresh em claro no arquivo")
        assertTrue(!asText.contains(email), "e-mail em claro no arquivo")
    }

    @Test
    fun everyWriteUsesANewIv() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val vault = KeystoreClaudeVault(dir, TestClaudeKeys())
        vault.save(account(), tokens())
        val first = File(dir, "claude_vault.bin").readBytes().copyOfRange(1, 13)

        vault.save(account(), tokens())
        val second = File(dir, "claude_vault.bin").readBytes().copyOfRange(1, 13)

        assertTrue(!first.contentEquals(second), "IV repetido entre gravações")
    }

    @Test
    fun corruptedFileIsTreatedAsEmptyAndIsNotDeletedSilently() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val keys = TestClaudeKeys()
        val vault = KeystoreClaudeVault(dir, keys)
        vault.save(account(), tokens())
        val file = File(dir, "claude_vault.bin")
        val bytes = file.readBytes()
        bytes[bytes.size - 1] = (bytes[bytes.size - 1].toInt() xor 0x55).toByte()
        file.writeBytes(bytes)

        val reopened = KeystoreClaudeVault(dir, keys)

        assertEquals(emptyList<ClaudeAccount>(), reopened.accounts())
        assertEquals(null, reopened.load("conta-1"))
        assertTrue(file.exists(), "arquivo corrompido foi apagado sem gravação nova")
    }

    @Test
    fun lostKeyLooksLikeAnEmptyVaultUntilTheNextWrite() = runBlocking {
        val dir = folder.newFolder("nobackup")
        KeystoreClaudeVault(dir, TestClaudeKeys()).save(account(), tokens())

        val withoutKey = KeystoreClaudeVault(dir, TestClaudeKeys())

        assertEquals(emptyList<ClaudeAccount>(), withoutKey.accounts())
        assertTrue(File(dir, "claude_vault.bin").exists())
    }

    @Test
    fun unknownFormatVersionIsCorrupt() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val keys = TestClaudeKeys()
        KeystoreClaudeVault(dir, keys).save(account(), tokens())
        val file = File(dir, "claude_vault.bin")
        val bytes = file.readBytes()
        bytes[0] = 9
        file.writeBytes(bytes)

        assertEquals(emptyList<ClaudeAccount>(), KeystoreClaudeVault(dir, keys).accounts())
    }

    @Test
    fun deleteForgetsTheAccountCompletely() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val vault = KeystoreClaudeVault(dir, TestClaudeKeys())
        vault.save(account(), tokens())

        vault.delete("conta-1")

        assertEquals(emptyList<ClaudeAccount>(), vault.accounts())
        assertEquals(null, vault.load("conta-1"))
    }

    @Test
    fun writeFailurePropagatesAndTemporaryFileDoesNotRemainAfterSuccess() = runBlocking {
        val blocker = folder.newFile("nao-e-pasta")
        val blockedVault = KeystoreClaudeVault(blocker, TestClaudeKeys())
        expectIo { blockedVault.save(account(), tokens(refresh = "refresh-novo")) }
        assertTrue(Files.isRegularFile(blocker.toPath()))

        val dir = folder.newFolder("nobackup")
        KeystoreClaudeVault(dir, TestClaudeKeys()).save(account(), tokens())
        assertTrue(!File(dir, "claude_vault.bin.tmp").exists())
    }

    @Test
    fun readIoFailureIsNotCorruptAndTheNextSaveKeepsTheOtherAccounts() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val keys = TestClaudeKeys()
        val vault = KeystoreClaudeVault(dir, keys)
        vault.save(account(), tokens())
        val bia = account(id = "conta-2", name = "Bia", mail = null)
        vault.save(bia, tokens(refresh = "refresh-bia"))

        val file = File(dir, "claude_vault.bin")
        val backup = File(dir, "backup.bin")
        assertTrue(file.renameTo(backup), "não consegui preparar a falha")
        assertTrue(file.mkdir(), "não consegui simular a falha de leitura")

        expectIo { vault.save(account(id = "conta-3", name = "Caio", mail = null), tokens()) }

        assertTrue(file.delete())
        assertTrue(backup.renameTo(file))
        assertEquals(listOf(account(), bia), KeystoreClaudeVault(dir, keys).accounts())
    }

    @Test
    fun keystoreErrorOnSaveBecomesIoExceptionAndWritesNothing() = runBlocking {
        val dir = folder.newFolder("nobackup")
        expectIo { KeystoreClaudeVault(dir, BrokenClaudeKeys(null, ProviderException("keystore fora"))).save(account(), tokens()) }
        expectIo { KeystoreClaudeVault(dir, BrokenClaudeKeys(null, KeyStoreException("chave ilegível"))).save(account(), tokens()) }
        assertTrue(!File(dir, "claude_vault.bin").exists(), "gravou mesmo com o Keystore falhando")
    }

    @Test
    fun keystoreErrorOnReadIsIoExceptionNotAnEmptyVault() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val keys = TestClaudeKeys()
        KeystoreClaudeVault(dir, keys).save(account(), tokens())
        val broken = KeystoreClaudeVault(dir, BrokenClaudeKeys(ProviderException("keystore fora"), null))

        expectIo { broken.load("conta-1") }
        assertEquals(refreshToken, KeystoreClaudeVault(dir, keys).load("conta-1")?.refreshToken)
    }

    @Test
    fun deleteFailingWritePropagatesAndKeepsTheOldVault() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val keys = TestClaudeKeys()
        val vault = KeystoreClaudeVault(dir, keys)
        vault.save(account(), tokens())
        File(dir, "claude_vault.bin.tmp").mkdir()

        expectIo { vault.delete("conta-1") }

        assertEquals(refreshToken, KeystoreClaudeVault(dir, keys).load("conta-1")?.refreshToken)
    }
}
