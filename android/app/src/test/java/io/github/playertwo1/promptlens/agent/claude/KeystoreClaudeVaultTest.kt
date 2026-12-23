package io.github.playertwo1.promptlens.agent.claude

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentMessage
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.DisconnectResult
import io.github.playertwo1.promptlens.agent.VaultKeys
import io.github.playertwo1.promptlens.agent.assertEquals
import io.github.playertwo1.promptlens.agent.assertTrue
import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.security.KeyStoreException
import java.security.ProviderException
import java.util.concurrent.atomic.AtomicInteger
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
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

/** Chave de teste que conta leituras (find) e gravações cifradas (findOrCreate). */
private class CountingClaudeVaultKeys : VaultKeys {
    private val delegate = TestClaudeKeys()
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

    private fun numberedAccount(i: Int) = ClaudeAccount(
        id = "claude-$i",
        email = "user$i@exemplo.invalido",
        displayName = "Claude $i",
    )

    private fun tokens(
        access: String = accessToken,
        refresh: String = refreshToken,
        expiresAtMs: Long = 1_900_000_000_000L,
    ) = ClaudeTokens(accessToken = access, refreshToken = refresh, expiresAtMs = expiresAtMs)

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

    @Test
    fun reloadUsesSingleDecryptionFor1And3And10Accounts() = runBlocking {
        for (count in listOf(1, 3, 10)) {
            val dir = folder.newFolder("claude-reload-$count")
            val keys = CountingClaudeVaultKeys()
            val vault = KeystoreClaudeVault(dir, keys)
            repeat(count) { i ->
                vault.save(numberedAccount(i), tokens(expiresAtMs = 5_000_000L))
            }

            val adapter = ClaudeAdapter(vault = vault)
            keys.resetCounts()
            adapter.reload()

            assertEquals(1, keys.findCalls, "reload com $count contas deve decifrar o cofre 1 vez")
            assertEquals(0, keys.findOrCreateCalls, "reload não deve gravar no cofre")
            assertEquals(count, adapter.accounts.value.size)
            assertTrue(adapter.accounts.value.all { it.status == AccountStatus.Ready })
        }
    }

    @Test
    fun tokenRefreshUsesAtMostTwoDecryptionsAndPreservesAccountMetadata() = runBlocking {
        val server = MockWebServer().apply { start() }
        try {
            val dir = folder.newFolder("claude-refresh")
            val keys = CountingClaudeVaultKeys()
            val vault = KeystoreClaudeVault(dir, keys)
            repeat(3) { i ->
                vault.save(numberedAccount(i), tokens(expiresAtMs = 1_050_000L))
            }

            server.enqueue(
                MockResponse()
                    .setResponseCode(200)
                    .setBody("""{"access_token":"new_tok","refresh_token":"ref_tok_2","expires_in":3600}"""),
            )
            server.enqueue(
                MockResponse()
                    .setResponseCode(200)
                    .setHeader("Content-Type", "text/event-stream")
                    .setBody(
                        "data: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"Ok\"}}\n\n" +
                            "data: [DONE]\n\n",
                    ),
            )

            val adapter = ClaudeAdapter(
                vault = vault,
                endpoints = ClaudeEndpoints(
                    tokenUrl = server.url("/oauth/token").toString(),
                    messagesUrl = server.url("/v1/messages").toString(),
                ),
                http = OkHttpClient(),
                clock = { 1_000_000L },
            )
            adapter.reload()

            keys.resetCounts()
            val events = adapter.send(
                AgentRequest(
                    requestId = "r1",
                    sessionId = "s1",
                    account = AccountRef(ClaudeAdapter.PROVIDER_ID, "claude-0"),
                    model = "claude-sonnet-4-5",
                    system = null,
                    history = listOf(AgentMessage(AgentRole.User, "oi")),
                    effort = null,
                ),
            ).toList()

            assertEquals(listOf(AgentEvent.Started, AgentEvent.Delta("Ok"), AgentEvent.Completed("Ok")), events)
            assertTrue(keys.findCalls <= 2, "refresh do Claude deve fazer no máximo 2 leituras, fez ${keys.findCalls}")
            assertEquals(1, keys.findOrCreateCalls, "refresh do Claude deve gravar o cofre 1 vez")

            val savedEntry = vault.loadEntry("claude-0")
            assertEquals("new_tok", savedEntry?.tokens?.accessToken)
            assertEquals("user0@exemplo.invalido", savedEntry?.account?.email)
            assertEquals("Claude 0", savedEntry?.account?.displayName)
        } finally {
            server.shutdown()
        }
    }

    @Test
    fun disconnectUsesConstantDecryptionsAndOneWriteRegardlessOfAccountCount() = runBlocking {
        val dir = folder.newFolder("claude-disconnect")
        val keys = CountingClaudeVaultKeys()
        val vault = KeystoreClaudeVault(dir, keys)
        repeat(10) { i ->
            vault.save(numberedAccount(i), tokens(expiresAtMs = 5_000_000L))
        }

        val adapter = ClaudeAdapter(vault = vault)
        adapter.reload()

        keys.resetCounts()
        val result = adapter.disconnect(AccountRef(ClaudeAdapter.PROVIDER_ID, "claude-0"))

        assertEquals(DisconnectResult.Disconnected, result)
        assertEquals(3, keys.findCalls)
        assertEquals(1, keys.findOrCreateCalls)
        assertEquals(9, adapter.accounts.value.size)
        assertTrue(adapter.accounts.value.none { it.ref.accountId == "claude-0" })
    }

    @Test
    fun accountSnapshotsAndLoadEntryPreserveErrorSemantics() = runBlocking {
        val dir = folder.newFolder("claude-errors")
        val keys = CountingClaudeVaultKeys()
        KeystoreClaudeVault(dir, keys).save(numberedAccount(0), tokens(expiresAtMs = 5_000_000L))

        // Chave perdida -> vazio/nulo sem apagar arquivo.
        val withoutKey = KeystoreClaudeVault(dir, CountingClaudeVaultKeys())
        assertEquals(emptyList<ClaudeAccountSnapshot>(), withoutKey.accountSnapshots())
        assertEquals(null, withoutKey.loadEntry("claude-0"))
        assertTrue(File(dir, "claude_vault.bin").exists())

        // Erro do Keystore -> IOException.
        val broken = KeystoreClaudeVault(dir, BrokenClaudeKeys(ProviderException("keystore fora"), null))
        expectIo { broken.accountSnapshots() }
        expectIo { broken.loadEntry("claude-0") }

        // Arquivo corrompido -> vazio/nulo sem apagar arquivo.
        val file = File(dir, "claude_vault.bin")
        val bytes = file.readBytes()
        bytes[bytes.size - 1] = (bytes[bytes.size - 1].toInt() xor 0x55).toByte()
        file.writeBytes(bytes)
        val reopened = KeystoreClaudeVault(dir, keys)
        assertEquals(emptyList<ClaudeAccountSnapshot>(), reopened.accountSnapshots())
        assertEquals(null, reopened.loadEntry("claude-0"))
        assertTrue(file.exists())
    }
}
