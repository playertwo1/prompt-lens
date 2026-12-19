package io.github.playertwo1.promptlens.agent.claude

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentMessage
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.DisconnectResult
import java.io.File
import java.io.IOException
import java.security.ProviderException
import java.util.concurrent.atomic.AtomicInteger
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

private class CountingClaudeVaultKeys : ClaudeVaultKeys {
    var key: SecretKey? = null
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
        return key
    }

    override fun findOrCreate(): SecretKey {
        createCount.incrementAndGet()
        return key ?: KeyGenerator.getInstance("AES").apply { init(256) }.generateKey().also { key = it }
    }
}

private class BrokenClaudeVaultKeys(private val findFailure: Throwable) : ClaudeVaultKeys {
    override fun find(): SecretKey? {
        throw findFailure
    }

    override fun findOrCreate(): SecretKey {
        error("não deveria gravar")
    }
}

class KeystoreClaudeVaultTest {
    @get:Rule
    val folder = TemporaryFolder()

    private fun account(i: Int) = ClaudeAccount(
        id = "claude-$i",
        email = "user$i@exemplo.invalido",
        displayName = "Claude $i",
    )

    private fun tokens(expiresAtMs: Long = 5_000_000L) = ClaudeTokens(
        accessToken = "acc-secret",
        refreshToken = "ref-secret",
        expiresAtMs = expiresAtMs,
    )

    @Test
    fun reloadUsesSingleDecryptionFor1And3And10Accounts() = runBlocking {
        for (count in listOf(1, 3, 10)) {
            val dir = folder.newFolder("claude-reload-$count")
            val keys = CountingClaudeVaultKeys()
            val vault = KeystoreClaudeVault(dir, keys)
            repeat(count) { i ->
                vault.save(account(i), tokens())
            }

            val adapter = ClaudeAdapter(vault = vault)
            keys.resetCounts()
            adapter.reload()

            assertEquals("reload com $count contas deve decifrar o cofre 1 vez", 1, keys.findCalls)
            assertEquals("reload não deve gravar no cofre", 0, keys.findOrCreateCalls)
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
                vault.save(account(i), tokens(expiresAtMs = 1_050_000L))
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
            assertTrue("refresh do Claude deve fazer no máximo 2 leituras, fez ${keys.findCalls}", keys.findCalls <= 2)
            assertEquals("refresh do Claude deve gravar o cofre 1 vez", 1, keys.findOrCreateCalls)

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
            vault.save(account(i), tokens())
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
        KeystoreClaudeVault(dir, keys).save(account(0), tokens())

        // Chave perdida -> vazio/nulo sem apagar arquivo.
        val withoutKey = KeystoreClaudeVault(dir, CountingClaudeVaultKeys())
        assertEquals(emptyList<ClaudeAccountSnapshot>(), withoutKey.accountSnapshots())
        assertNull(withoutKey.loadEntry("claude-0"))
        assertTrue(File(dir, "claude_vault.bin").exists())

        // Erro do Keystore -> IOException.
        val broken = KeystoreClaudeVault(dir, BrokenClaudeVaultKeys(ProviderException("keystore fora")))
        expectIo { broken.accountSnapshots() }
        expectIo { broken.loadEntry("claude-0") }

        // Arquivo corrompido -> vazio/nulo sem apagar arquivo.
        val file = File(dir, "claude_vault.bin")
        val bytes = file.readBytes()
        bytes[bytes.size - 1] = (bytes[bytes.size - 1].toInt() xor 0x55).toByte()
        file.writeBytes(bytes)
        val reopened = KeystoreClaudeVault(dir, keys)
        assertEquals(emptyList<ClaudeAccountSnapshot>(), reopened.accountSnapshots())
        assertNull(reopened.loadEntry("claude-0"))
        assertTrue(file.exists())
    }

    private suspend fun expectIo(block: suspend () -> Unit) {
        try {
            block()
        } catch (_: IOException) {
            return
        }
        throw AssertionError("esperava IOException")
    }
}
