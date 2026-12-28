package io.github.playertwo1.promptlens.agent.codex

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.DisconnectResult
import io.github.playertwo1.promptlens.agent.VaultKeys
import io.github.playertwo1.promptlens.agent.assertEquals
import io.github.playertwo1.promptlens.agent.assertTrue
import io.github.playertwo1.promptlens.codex.CodexAccount
import io.github.playertwo1.promptlens.codex.CodexAccountSnapshot
import io.github.playertwo1.promptlens.codex.CodexClock
import io.github.playertwo1.promptlens.codex.CodexEndpoints
import io.github.playertwo1.promptlens.codex.CodexTokens
import kotlinx.coroutines.runBlocking
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.security.KeyStoreException
import java.security.ProviderException
import java.util.concurrent.atomic.AtomicInteger
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey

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

/** Chave de teste que conta leituras (find) e gravações cifradas (findOrCreate). */
private class CountingVaultKeys : VaultKeys {
    private val delegate = TestKeys()
    private val findCount = AtomicInteger(0)
    private val createCount = AtomicInteger(0)

    val findCalls: Int get() = findCount.get()
    val findOrCreateCalls: Int get() = createCount.get()

    fun resetCounts() {
        findCount.set(0)
        createCount.set(0)
    }

    override fun find(): SecretKey? {
        findCount.incrementAndGet()
        return delegate.find()
    }

    override fun findOrCreate(): SecretKey {
        createCount.incrementAndGet()
        return delegate.findOrCreate()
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

        assertTrue(dir.listFiles { f -> f.name.endsWith(".tmp") }.orEmpty().isEmpty())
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
        // Diretório somente leitura impede criar o temporário único: a troca atômica não acontece.
        assumeTrue("sistema de arquivos não permite diretório somente leitura", dir.setWritable(false))
        try {
            expectIo { vault.clearTokens("conta-1") }
            expectIo { vault.remove("conta-1") }
        } finally {
            dir.setWritable(true)
        }

        assertEquals(refreshToken, KeystoreCodexVault(dir, keys).load("conta-1")?.refresh)
    }

    @Test
    fun accountSnapshotsAndLoadEntryPreserveErrorSemantics() = runBlocking {
        val dir = folder.newFolder("nobackup")
        val keys = TestKeys()
        KeystoreCodexVault(dir, keys).save(account(), tokens())

        // Chave perdida -> vazio/nulo sem apagar arquivo.
        val withoutKey = KeystoreCodexVault(dir, TestKeys())
        assertEquals(emptyList<CodexAccountSnapshot>(), withoutKey.accountSnapshots())
        assertEquals(null, withoutKey.loadEntry("conta-1"))
        assertTrue(File(dir, "codex-vault.bin").exists())

        // Erro do Keystore -> IOException.
        val broken = KeystoreCodexVault(dir, BrokenKeys(ProviderException("keystore fora"), null))
        expectIo { broken.accountSnapshots() }
        expectIo { broken.loadEntry("conta-1") }

        // Arquivo corrompido -> vazio/nulo sem apagar arquivo.
        val file = File(dir, "codex-vault.bin")
        val bytes = file.readBytes()
        bytes[bytes.size - 1] = (bytes[bytes.size - 1].toInt() xor 0x55).toByte()
        file.writeBytes(bytes)
        val reopened = KeystoreCodexVault(dir, keys)
        assertEquals(emptyList<CodexAccountSnapshot>(), reopened.accountSnapshots())
        assertEquals(null, reopened.loadEntry("conta-1"))
        assertTrue(file.exists())
    }

    @Test
    fun codexAdapterReloadUsesSingleDecryptionFor1And3And10Accounts() = runBlocking {
        for (count in listOf(1, 3, 10)) {
            val dir = folder.newFolder("codex-reload-$count")
            val keys = CountingVaultKeys()
            val vault = KeystoreCodexVault(dir, keys)
            repeat(count) { i ->
                val id = "conta-$i"
                vault.save(CodexAccount(id, "cliente-$i", "User $i", "u$i@exemplo.invalido"), tokens())
            }
            if (count >= 3) {
                vault.clearTokens("conta-1")
            }

            val adapter = CodexAdapter(vault)
            keys.resetCounts()
            adapter.reload()

            assertEquals(1, keys.findCalls, "reload com $count contas deve decifrar o cofre exatamente 1 vez")
            assertEquals(0, keys.findOrCreateCalls, "reload não deve gravar no cofre")
            assertEquals(count, adapter.accounts.value.size)
            if (count >= 3) {
                assertEquals(AccountStatus.ReauthRequired, adapter.accounts.value.first { it.ref.accountId == "conta-1" }.status)
                assertEquals(AccountStatus.Ready, adapter.accounts.value.first { it.ref.accountId == "conta-0" }.status)
            } else {
                assertEquals(AccountStatus.Ready, adapter.accounts.value.single().status)
            }
        }
    }

    @Test
    fun codexTokenRefreshUsesAtMostTwoDecryptionsAndOneWrite() = runBlocking {
        val server = MockWebServer().apply { start() }
        try {
            val dir = folder.newFolder("codex-refresh")
            val keys = CountingVaultKeys()
            val vault = KeystoreCodexVault(dir, keys)
            val nowMs = 1_000_000L
            repeat(3) { i ->
                val expired = CodexTokens("old-access-$i", "old-refresh-$i", "id-$i", nowMs + 10_000L)
                vault.save(CodexAccount("conta-$i", "cliente-$i", "User $i", "u$i@exemplo.invalido"), expired)
            }
            server.enqueue(
                MockResponse().setHeader("Content-Type", "application/json")
                    .setBody("""{"access_token":"new-access","refresh_token":"new-refresh","expires_in":3600}"""),
            )
            server.enqueue(
                MockResponse().setHeader("Content-Type", "application/json")
                    .setBody("""{"models":[{"slug":"m1","display_name":"Modelo 1","visibility":"list"}]}"""),
            )
            val base = server.url("/").toString().trimEnd('/')
            val endpoints = CodexEndpoints(
                authorize = "$base/authorize",
                token = "$base/token",
                revocation = "$base/revoke",
                jwks = "$base/jwks",
                issuer = base,
                apiBase = "$base/v1",
                allowInsecureForTests = true,
            )
            val adapter = CodexAdapter(vault, endpoints, clock = CodexClock { nowMs })

            keys.resetCounts()
            val models = adapter.models(AccountRef(CodexAdapter.PROVIDER_ID, "conta-0"))

            assertEquals(listOf("m1"), models.map { it.id })
            assertTrue(keys.findCalls <= 2, "refresh do Codex deve fazer no máximo 2 leituras, fez ${keys.findCalls}")
            assertEquals(1, keys.findOrCreateCalls, "refresh do Codex deve gravar o cofre 1 vez")
            assertEquals("new-access", vault.load("conta-0")?.access)
            assertEquals("new-refresh", vault.load("conta-0")?.refresh)
        } finally {
            server.shutdown()
        }
    }

    @Test
    fun codexAdapterDisconnectUsesAtMostThreeDecryptionsAndOneAtomicWrite() = runBlocking {
        val server = MockWebServer().apply { start() }
        try {
            val dir = folder.newFolder("codex-disconnect")
            val keys = CountingVaultKeys()
            val vault = KeystoreCodexVault(dir, keys)
            repeat(10) { i ->
                vault.save(CodexAccount("conta-$i", "cliente-$i", "User $i", "u$i@exemplo.invalido"), tokens())
            }
            server.enqueue(MockResponse().setResponseCode(200))
            val base = server.url("/").toString().trimEnd('/')
            val endpoints = CodexEndpoints(
                authorize = "$base/authorize",
                token = "$base/token",
                revocation = "$base/revoke",
                jwks = "$base/jwks",
                issuer = base,
                apiBase = "$base/v1",
                allowInsecureForTests = true,
            )
            val adapter = CodexAdapter(vault, endpoints)
            adapter.reload()

            keys.resetCounts()
            val result = adapter.disconnect(AccountRef(CodexAdapter.PROVIDER_ID, "conta-0"))

            assertEquals(DisconnectResult.Disconnected, result)
            assertTrue(keys.findCalls <= 3, "disconnect do Codex deve fazer no máximo 3 leituras, fez ${keys.findCalls}")
            assertEquals(1, keys.findOrCreateCalls, "disconnect do Codex deve fazer 1 escrita atômica em vez de 2")
            assertEquals(9, adapter.accounts.value.size)
            assertTrue(adapter.accounts.value.none { it.ref.accountId == "conta-0" })
        } finally {
            server.shutdown()
        }
    }
}
