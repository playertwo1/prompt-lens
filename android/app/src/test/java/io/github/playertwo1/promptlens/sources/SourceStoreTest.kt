package io.github.playertwo1.promptlens.sources

import io.github.playertwo1.promptlens.agent.AccountRef
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Before
import org.junit.Test
import java.io.File
import java.nio.file.Files

/** Testes de persistência, isolamento Atlas/Boreal, recuperação de corrupção e versão futura no SourceStore. */
class SourceStoreTest {
    private lateinit var tempDir: File

    @Before
    fun setUp() {
        tempDir = Files.createTempDirectory("source-store-test-").toFile()
    }

    @After
    fun tearDown() {
        tempDir.deleteRecursively()
    }

    private fun sampleSource(
        id: String,
        projectId: String,
        name: String = "Doc",
        revision: String = "rev-1",
    ) = SourceRef(
        id = id,
        projectId = projectId,
        kind = SourceKind.Drive,
        account = AccountRef("google", "conta-a", null),
        itemId = "file-$id",
        name = name,
        path = null,
        revision = revision,
        mimeType = DriveClient.MIME_GOOGLE_DOC,
        linkedAt = 1000L,
        readAt = 2000L,
    )

    @Test
    fun emptyStoreIsReadyAndNotAnError() {
        val store = SourceStore(File(tempDir, "sources.json"))
        assertEquals(SourceStoreLoadState.Ready, store.state.value.loadState)
        assertFalse(store.isReadOnly)
        assertTrue(store.listFor("proj-atlas").isEmpty())
    }

    @Test
    fun atlasAndBorealAreStrictlyIsolated() {
        val file = File(tempDir, "sources.json")
        val store = SourceStore(file)
        val atlasDoc = sampleSource("s1", "proj-atlas", "Especificação Atlas")
        val borealDoc = sampleSource("s2", "proj-boreal", "Guia Boreal")

        store.link(atlasDoc)
        store.link(borealDoc)

        assertEquals(listOf(atlasDoc), store.listFor("proj-atlas"))
        assertEquals(listOf(borealDoc), store.listFor("proj-boreal"))
        assertFalse(store.unlink("proj-boreal", "s1"))
        assertEquals(listOf(atlasDoc), store.listFor("proj-atlas"))

        val reloaded = SourceStore(file)
        assertEquals(listOf(atlasDoc), reloaded.listFor("proj-atlas"))
        assertEquals(listOf(borealDoc), reloaded.listFor("proj-boreal"))
        assertFalse("Arquivo não deve conter campo de token", file.readText().contains("token", ignoreCase = true))
    }

    @Test
    fun replaceAndUnlinkPersistAtomically() {
        val file = File(tempDir, "sources.json")
        val store = SourceStore(file)
        val first = sampleSource("s1", "proj-atlas", "Original", "rev-1")
        val second = sampleSource("s2", "proj-atlas", "Substituto", "rev-2")

        store.link(first)
        assertTrue(store.replace("proj-atlas", "s1", second))
        assertEquals(listOf(second), store.listFor("proj-atlas"))
        assertEquals(listOf(second), SourceStore(file).listFor("proj-atlas"))

        assertTrue(store.unlink("proj-atlas", "s2"))
        assertTrue(store.listFor("proj-atlas").isEmpty())
        assertTrue(SourceStore(file).listFor("proj-atlas").isEmpty())
    }

    @Test
    fun corruptFileIsPreservedWithIlegivelSuffixNeverDeleted() {
        val file = File(tempDir, "sources.json")
        val brokenContent = "{ json quebrado !!!"
        file.writeText(brokenContent, Charsets.UTF_8)

        val store = SourceStore(file)
        val loadState = store.state.value.loadState
        assertTrue(loadState is SourceStoreLoadState.RecoveredFromCorrupt)
        val backup1 = (loadState as SourceStoreLoadState.RecoveredFromCorrupt).backupFile
        assertEquals("sources.json.ilegivel.1", backup1.name)
        assertTrue(backup1.exists())
        assertEquals(brokenContent, backup1.readText(Charsets.UTF_8))
        assertFalse(store.isReadOnly)

        // Segunda corrupção cria .ilegivel.2 sem sobrescrever .ilegivel.1
        file.writeText("{\"schema\": 0, \"sources\": []}", Charsets.UTF_8)
        val store2 = SourceStore(file)
        val loadState2 = store2.state.value.loadState as SourceStoreLoadState.RecoveredFromCorrupt
        assertEquals("sources.json.ilegivel.2", loadState2.backupFile.name)
        assertTrue(backup1.exists())
        assertTrue(loadState2.backupFile.exists())
    }

    @Test
    fun readFailureNeitherMovesNorOverwritesTheFile() {
        // Uma pasta no lugar do arquivo faz a leitura falhar sem dizer nada sobre o conteúdo.
        val file = File(tempDir, "sources.json").apply { mkdirs() }
        val store = SourceStore(file)
        assertEquals(SourceStoreLoadState.Unreadable, store.state.value.loadState)
        assertTrue(store.isReadOnly)
        assertTrue(file.isDirectory)
        assertEquals(1, tempDir.listFiles()?.size)
    }

    @Test
    fun futureSchemaRemainsIntactAndReadOnly() {
        val file = File(tempDir, "sources.json")
        val futureContent = """{"schema":99,"sources":[],"campoFuturo":true}"""
        file.writeText(futureContent, Charsets.UTF_8)

        val store = SourceStore(file)
        assertTrue(store.isReadOnly)
        assertEquals(SourceStoreLoadState.FutureSchema(99), store.state.value.loadState)

        try {
            store.link(sampleSource("s1", "proj-atlas"))
            fail("Esperava SourceStoreReadOnlyException")
        } catch (expected: SourceStoreReadOnlyException) {
            assertEquals(99, expected.schemaVersion)
        }

        assertEquals(futureContent, file.readText(Charsets.UTF_8))
        assertTrue(tempDir.listFiles()?.none { it.name.contains(".ilegivel.") } == true)
    }
}
