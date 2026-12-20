package io.github.playertwo1.promptlens.agent.codex

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.codex.CodexAccount
import io.github.playertwo1.promptlens.codex.CodexTokens
import java.io.File
import java.security.KeyStore
import java.util.UUID
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/** Cofre real no AndroidKeyStore do emulador: ida e volta, arquivo sem segredo em claro, chave perdida. */
@RunWith(AndroidJUnit4::class)
class KeystoreCodexVaultDeviceTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private lateinit var dir: File

    private val accessToken = "AT-SECRET-dispositivo-${UUID.randomUUID()}"
    private val refreshToken = "RT-SECRET-dispositivo-${UUID.randomUUID()}"
    private val email = "dono-dispositivo@exemplo.invalido"

    @Before
    fun setUp() {
        dir = File(context.noBackupFilesDir, "vault-teste-${UUID.randomUUID()}")
    }

    @After
    fun tearDown() {
        dir.deleteRecursively()
    }

    private fun account() = CodexAccount("conta-dispositivo", "cliente-dispositivo", "Dono", email)
    private fun tokens() = CodexTokens(accessToken, refreshToken, "id-token", 1_900_000_000_000L)

    @Test
    fun savedAccountComesBackFromANewInstance() = runBlocking {
        KeystoreCodexVault(dir).save(account(), tokens())

        val reopened = KeystoreCodexVault(dir)

        assertEquals(listOf(account()), reopened.accounts())
        assertEquals(refreshToken, reopened.load(account().id)?.refresh)
    }

    @Test
    fun theFileNeverHoldsTokenOrEmailInClear() = runBlocking {
        KeystoreCodexVault(dir).save(account(), tokens())

        val text = String(File(dir, "codex-vault.bin").readBytes(), Charsets.ISO_8859_1)

        assertFalse(text.contains(accessToken))
        assertFalse(text.contains(refreshToken))
        assertFalse(text.contains(email))
    }

    @Test
    fun ivChangesOnEveryWrite() = runBlocking {
        val vault = KeystoreCodexVault(dir)
        vault.save(account(), tokens())
        val first = File(dir, "codex-vault.bin").readBytes().copyOfRange(1, 13)
        vault.save(account(), tokens())
        val second = File(dir, "codex-vault.bin").readBytes().copyOfRange(1, 13)

        assertFalse(first.contentEquals(second))
    }

    @Test
    fun corruptedFileDoesNotCrashAndIsNotDeletedByReading() = runBlocking {
        KeystoreCodexVault(dir).save(account(), tokens())
        val file = File(dir, "codex-vault.bin")
        val bytes = file.readBytes()
        bytes[bytes.size - 2] = (bytes[bytes.size - 2].toInt() xor 0x3c).toByte()
        file.writeBytes(bytes)

        val reopened = KeystoreCodexVault(dir)

        assertEquals(emptyList<CodexAccount>(), reopened.accounts())
        assertNull(reopened.load(account().id))
        assertTrue(file.exists())
    }

    @Test
    fun deletedKeyIsTreatedAsEmptyAndTheVaultRecoversOnTheNextSave() = runBlocking {
        KeystoreCodexVault(dir).save(account(), tokens())
        KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.deleteEntry("promptlens.codex.vault.v1")

        val afterLoss = KeystoreCodexVault(dir)
        assertEquals(emptyList<CodexAccount>(), afterLoss.accounts())

        afterLoss.save(account(), tokens())
        assertEquals(listOf(account()), KeystoreCodexVault(dir).accounts())
    }

    @Test
    fun hostIdIsStableAcrossInstances() = runBlocking {
        val first = KeystoreCodexVault(dir).hostId()
        val second = KeystoreCodexVault(dir).hostId()

        assertTrue(first.startsWith("urn:uuid:"))
        assertEquals(first, second)
    }
}
