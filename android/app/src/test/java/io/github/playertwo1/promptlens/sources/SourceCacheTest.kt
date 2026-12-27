package io.github.playertwo1.promptlens.sources

import io.github.playertwo1.promptlens.agent.AccountRef
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Before
import org.junit.Test
import java.io.File
import java.nio.file.Files

/** Testes do cache cifrado isolado por (projeto, conta, itemId, revisão). */
class SourceCacheTest {
    private lateinit var tempDir: File

    /** Cifra reversível simples para testes: garante que bytes no disco não fiquem em texto plano. */
    private val testCipher = object : SourceCipher {
        override fun seal(plain: ByteArray): ByteArray = ByteArray(plain.size) { i -> (plain[i].toInt() xor 0x5A).toByte() }
        override fun open(sealed: ByteArray): ByteArray = ByteArray(sealed.size) { i -> (sealed[i].toInt() xor 0x5A).toByte() }
    }

    @Before
    fun setUp() {
        tempDir = Files.createTempDirectory("source-cache-test-").toFile()
    }

    @After
    fun tearDown() {
        tempDir.deleteRecursively()
    }

    private fun source(
        projectId: String = "proj-atlas",
        accountId: String = "conta-a",
        itemId: String = "doc-1",
        revision: String = "rev-1",
    ) = SourceRef(
        id = "src-$itemId",
        projectId = projectId,
        kind = SourceKind.Drive,
        account = AccountRef("google", accountId, null),
        itemId = itemId,
        name = "Documento",
        path = null,
        revision = revision,
        mimeType = DriveClient.MIME_GOOGLE_DOC,
        linkedAt = 1000L,
        readAt = 2000L,
    )

    @Test
    fun storesEncryptedWithSha256PathAndIsolatesProjectsAndAccounts() {
        val cache = SourceCache(tempDir, testCipher)
        val atlas = source(projectId = "proj-atlas", accountId = "conta-a", itemId = "doc-1", revision = "rev-1")
        val boreal = source(projectId = "proj-boreal", accountId = "conta-a", itemId = "doc-1", revision = "rev-1")
        val otherAccount = source(projectId = "proj-atlas", accountId = "conta-b", itemId = "doc-1", revision = "rev-1")

        val secretMarker = "MARCADOR-PRIVADO-7f3a"
        assertTrue(cache.put(atlas, CachedSourceEntry("rev-1", secretMarker, cachedAt = 5000L)))

        // Isolamento estrito entre projetos e contas
        assertEquals(secretMarker, cache.get(atlas)?.content)
        assertNull(cache.get(boreal))
        assertNull(cache.get(otherAccount))

        // No disco: conteúdo cifrado e nome sem o identificador cru
        val diskFile = cache.entryFile(atlas.account, atlas.projectId, atlas.itemId, "rev-1")
        assertTrue(diskFile.isFile)
        assertFalse(diskFile.path.contains("proj-atlas"))
        assertFalse(diskFile.path.contains("doc-1"))
        assertFalse(diskFile.readBytes().toString(Charsets.UTF_8).contains(secretMarker))

        // toString não vaza conteúdo
        assertFalse(cache.get(atlas).toString().contains(secretMarker))
    }

    @Test
    fun blocksPathTraversalAttempts() {
        val cache = SourceCache(tempDir, testCipher)
        try {
            cache.resolveSafeRelative("../../escape.txt")
            fail("Esperava bloqueio de travessia")
        } catch (_: IllegalArgumentException) {
            // esperado
        }

        val tricky = source(itemId = "../../etc/passwd", revision = "../rev")
        val target = cache.entryFile(tricky.account, tricky.projectId, tricky.itemId, tricky.revision)
        assertTrue(target.canonicalPath.startsWith(tempDir.canonicalPath + File.separator))
    }

    @Test
    fun enforcesPerItemAndTotalByteCaps() {
        val cache = SourceCache(
            baseDir = tempDir,
            cipher = testCipher,
            maxItemBytes = 200L,
            maxTotalBytes = 320L,
        )
        val s1 = source(itemId = "doc-1", revision = "r1")
        val s2 = source(itemId = "doc-2", revision = "r1")

        // Item acima do teto por item é rejeitado
        assertFalse(cache.put(s1, CachedSourceEntry("r1", "x".repeat(250), cachedAt = 1000L)))
        assertNull(cache.get(s1))

        // Dois itens que juntos ultrapassam o teto total removem o mais antigo
        assertTrue(cache.put(s1, CachedSourceEntry("r1", "a".repeat(100), cachedAt = 1000L)))
        cache.entryFile(s1.account, s1.projectId, s1.itemId, "r1").setLastModified(1000L)
        assertTrue(cache.put(s2, CachedSourceEntry("r1", "b".repeat(100), cachedAt = 2000L)))

        assertTrue(cache.totalBytes() <= 320L)
        assertNotNull(cache.get(s2))
    }

    @Test
    fun purgeAndRevocationDeliverZeroBytes() {
        val cache = SourceCache(tempDir, testCipher)
        val atlasA = source(projectId = "proj-atlas", accountId = "conta-a", itemId = "doc-1")
        val borealA = source(projectId = "proj-boreal", accountId = "conta-a", itemId = "doc-2")
        val atlasB = source(projectId = "proj-atlas", accountId = "conta-b", itemId = "doc-1")

        assertTrue(cache.put(atlasA, CachedSourceEntry("rev-1", "texto-a1", 1000L)))
        assertTrue(cache.put(borealA, CachedSourceEntry("rev-1", "texto-a2", 1000L)))
        assertTrue(cache.put(atlasB, CachedSourceEntry("rev-1", "texto-b1", 1000L)))

        // Revogação de fonte apaga disco e impede leitura ou nova gravação
        cache.markRevoked(atlasA)
        assertNull(cache.get(atlasA))
        assertNull(cache.getLatest(atlasA))
        assertFalse(cache.put(atlasA, CachedSourceEntry("rev-2", "novo", 2000L)))
        assertNotNull(cache.get(borealA))

        // purgeAccount limpa toda a conta A sem tocar na conta B
        cache.purgeAccount(atlasA.account)
        assertNull(cache.get(borealA))
        assertEquals("texto-b1", cache.get(atlasB)?.content)
    }
}
