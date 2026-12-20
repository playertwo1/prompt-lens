package io.github.playertwo1.promptlens.agent.codex

import io.github.playertwo1.promptlens.agent.VaultKeys
import io.github.playertwo1.promptlens.agent.assertEquals
import io.github.playertwo1.promptlens.agent.assertTrue
import io.github.playertwo1.promptlens.codex.CodexAccount
import io.github.playertwo1.promptlens.codex.CodexTokens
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
private class TestKeys : VaultKeys {
    var key: SecretKey? = null

    override fun find(): SecretKey? = key

    override fun findOrCreate(): SecretKey = key ?: KeyGenerator.getInstance("AES").apply { init(256) }.generateKey().also { key = it }
}

/** Chaves que falham como o Keystore real pode falhar (exceções de provedor ou de Keystore). */
private class BrokenKeys(private val findFailure: Throwable?, private val createFailure: Throwable?) : VaultKeys {
    override fun find(): SecretKey? {
        findFailure?.let { throw it }
        return null
    }

    override fun findOrCreate(): SecretKey {
        createFailure?.let { throw it }
        error("não deveria chegar aqui")
    }
}

/** Confirma que o bloco lança IOException (e não outra coisa, nem nada). */
private suspend fun expectIo(block: suspend () -> Unit) {
    try {
        block()
    } catch (expected: IOException) {
        return
    }
    throw AssertionError("esperava IOException")
}

class KeystoreCodexVaultTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val accessToken = "token-de-acesso-SEGREDO-123"
    private val refreshToken = "refresh-SEGREDO-456"
    private val email = "pessoa@exemplo.invalido"

    private fun account() = CodexAccount("conta-1", "cliente-1", "Ana", email)
    private fun tokens(refresh: String = refreshToken) = CodexTokens(accessToken, refresh, "id-token", 1_900_000_000_000L)

    @Test
    fun savedAccountAndTokensComeBackAfterRecreatingTheVault() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val keys = TestKeys()
        KeystoreCodexVault(dir, keys).save(account(), tokens())

        val reopened = KeystoreCodexVault(dir, keys)

        assertEquals(listOf(account()), reopened.accounts())
        assertEquals(refreshToken, reopened.load("conta-1")?.refresh)
        assertEquals(accessToken, reopened.load("conta-1")?.access)
    }

    @Test
    fun tokenAndEmailNeverAppearInClearInTheFile() = runBlocking {
        val dir = folder.newFolder("nobackup")
        KeystoreCodexVault(dir, TestKeys()).save(account(), tokens())

        val bytes = File(dir, "codex-vault.bin").readBytes()
        val asText = String(bytes, Charsets.ISO_8859_1)

        assertTrue(!asText.contains(accessToken), "token de acesso em claro no arquivo")
        assertTrue(!asText.contains(refreshToken), "refresh em claro no arquivo")
        assertTrue(!asText.contains(email), "e-mail em claro no arquivo")
    }

    @Test
    fun everyWriteUsesANewIv() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val vault = KeystoreCodexVault(dir, TestKeys())
        vault.save(account(), tokens())
        val first = File(dir, "codex-vault.bin").readBytes().copyOfRange(1, 13)

        vault.save(account(), tokens())
        val second = File(dir, "codex-vault.bin").readBytes().copyOfRange(1, 13)

        assertTrue(!first.contentEquals(second), "IV repetido entre gravações")
    }

    @Test
    fun corruptedFileIsTreatedAsEmptyAndIsNotDeletedSilently() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val keys = TestKeys()
        val vault = KeystoreCodexVault(dir, keys)
        vault.save(account(), tokens())
        val file = File(dir, "codex-vault.bin")
        val bytes = file.readBytes()
        bytes[bytes.size - 1] = (bytes[bytes.size - 1].toInt() xor 0x55).toByte()
        file.writeBytes(bytes)

        val reopened = KeystoreCodexVault(dir, keys)

        assertEquals(emptyList<CodexAccount>(), reopened.accounts())
        assertEquals(null, reopened.load("conta-1"))
        assertTrue(file.exists(), "arquivo corrompido foi apagado sem gravação nova")
    }

    @Test
    fun lostKeyLooksLikeAnEmptyVaultUntilTheNextWrite() = runBlocking {
        val dir = folder.newFolder("nobackup")
        KeystoreCodexVault(dir, TestKeys()).save(account(), tokens())

        val withoutKey = KeystoreCodexVault(dir, TestKeys())

        assertEquals(emptyList<CodexAccount>(), withoutKey.accounts())
        assertTrue(File(dir, "codex-vault.bin").exists())
    }

    @Test
    fun unknownFormatVersionIsCorrupt() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val keys = TestKeys()
        KeystoreCodexVault(dir, keys).save(account(), tokens())
        val file = File(dir, "codex-vault.bin")
        val bytes = file.readBytes()
        bytes[0] = 9
        file.writeBytes(bytes)

        assertEquals(emptyList<CodexAccount>(), KeystoreCodexVault(dir, keys).accounts())
    }

    @Test
    fun clearTokensKeepsTheAccountForReauthentication() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val vault = KeystoreCodexVault(dir, TestKeys())
        vault.save(account(), tokens())

        vault.clearTokens("conta-1")

        assertEquals(listOf(account()), vault.accounts())
        assertEquals(null, vault.load("conta-1"))
    }

    @Test
    fun removeForgetsTheAccountCompletely() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val vault = KeystoreCodexVault(dir, TestKeys())
        vault.save(account(), tokens())

        vault.remove("conta-1")

        assertEquals(emptyList<CodexAccount>(), vault.accounts())
    }

    @Test
    fun hostIdIsCreatedOnceAndStaysStableAcrossInstances() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val first = KeystoreCodexVault(dir, TestKeys()).hostId()
        val second = KeystoreCodexVault(dir, TestKeys()).hostId()

        assertTrue(first.startsWith("urn:uuid:"), first)
        assertEquals(first, second)
    }

    @Test
    fun writeFailurePropagatesSoARotatedRefreshIsNeverLostSilently() {
        // O diretório é um arquivo comum: a gravação não consegue criar o arquivo do cofre.
        val blocker = folder.newFile("nao-e-pasta")
        val vault = KeystoreCodexVault(blocker, TestKeys())

        var failed = false
        try {
            runBlocking { vault.save(account(), tokens(refresh = "refresh-novo")) }
        } catch (expected: IOException) {
            failed = true
        }
        assertTrue(failed, "falha de gravação não propagou")
        assertTrue(Files.isRegularFile(blocker.toPath()))
    }

    @Test
    fun temporaryFileDoesNotRemainAfterASuccessfulWrite() = runBlocking {
        val dir = folder.newFolder("nobackup")
        KeystoreCodexVault(dir, TestKeys()).save(account(), tokens())

        assertTrue(!File(dir, "codex-vault.bin.tmp").exists())
    }

    @Test
    fun readIoFailureIsNotCorruptAndTheNextSaveKeepsTheOtherAccounts() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val keys = TestKeys()
        val vault = KeystoreCodexVault(dir, keys)
        vault.save(account(), tokens())
        val bia = CodexAccount("conta-2", "cliente-2", "Bia", null)
        vault.save(bia, tokens(refresh = "refresh-bia"))
        // Falha de E/S só na leitura: o arquivo vira diretório enquanto dura a falha.
        val file = File(dir, "codex-vault.bin")
        val backup = File(dir, "backup.bin")
        assertTrue(file.renameTo(backup), "não consegui preparar a falha")
        assertTrue(file.mkdir(), "não consegui simular a falha de leitura")

        expectIo { vault.save(CodexAccount("conta-3", "cliente-3", "Caio", null), tokens()) }

        assertTrue(file.delete())
        assertTrue(backup.renameTo(file))
        assertEquals(listOf(account(), bia), KeystoreCodexVault(dir, keys).accounts())
    }

    @Test
    fun keystoreErrorOnSaveBecomesIoExceptionAndWritesNothing() = runBlocking {
        val dir = folder.newFolder("nobackup")
        expectIo { KeystoreCodexVault(dir, BrokenKeys(null, ProviderException("keystore fora"))).save(account(), tokens()) }
        expectIo { KeystoreCodexVault(dir, BrokenKeys(null, KeyStoreException("chave ilegível"))).save(account(), tokens()) }
        assertTrue(!File(dir, "codex-vault.bin").exists(), "gravou mesmo com o Keystore falhando")
    }

    @Test
    fun keystoreErrorOnReadIsIoExceptionNotAnEmptyVault() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val keys = TestKeys()
        KeystoreCodexVault(dir, keys).save(account(), tokens())
        val broken = KeystoreCodexVault(dir, BrokenKeys(ProviderException("keystore fora"), null))

        expectIo { broken.load("conta-1") }
        assertEquals(refreshToken, KeystoreCodexVault(dir, keys).load("conta-1")?.refresh)
    }

    @Test
    fun clearTokensAndRemoveFailingWritesPropagateAndKeepTheOldVault() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val keys = TestKeys()
        val vault = KeystoreCodexVault(dir, keys)
        vault.save(account(), tokens())
        // Temporário da gravação atual não consegue ser criado: a troca atômica não acontece.
        File(dir, "codex-vault.bin.tmp").mkdir()

        expectIo { vault.clearTokens("conta-1") }
        expectIo { vault.remove("conta-1") }

        assertEquals(refreshToken, KeystoreCodexVault(dir, keys).load("conta-1")?.refresh)
    }
}
