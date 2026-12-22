package io.github.playertwo1.promptlens.skills

import io.github.playertwo1.promptlens.library.LibraryFile
import java.io.IOException
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SkillCatalogTest {
    private class Memory(var bytes: ByteArray? = null) : LibraryFile {
        var fail = false
        var quarantined = 0
        override fun read() = bytes
        override fun write(bytes: ByteArray) { if (fail) throw IOException("cheio") else this.bytes = bytes }
        override fun quarantine(): Boolean { quarantined++; bytes = null; return true }
    }

    private val plain = "---\nname: Tom de Voz\ndescription: >\n  Escreve como a marca\nversion: 2.1\nlicense: MIT\n---\n# Tom\nFrases curtas."

    private fun SkillCatalog.open(text: String) = (preview(text, "tom.md") as SkillImportResult.Preview).preview

    @Test
    fun importShowsAPreviewAndPersistsOnlyAfterInstall() = runTest {
        val file = Memory()
        val catalog = SkillCatalog(file).apply { load() }
        val preview = catalog.open(plain)
        assertEquals("tom-de-voz", preview.skill.id)
        assertEquals(2, preview.skill.version)
        assertEquals("MIT", preview.skill.license)
        assertEquals("Escreve como a marca", preview.skill.description)
        assertEquals("# Tom\nFrases curtas.", preview.skill.instructions)
        assertNull(file.bytes)

        assertTrue(catalog.install(preview))
        val again = SkillCatalog(file).apply { load() }
        assertEquals(listOf(preview.skill), again.state.value.imported)
        assertNotNull(again.usable(preview.skill.ref))
    }

    @Test
    fun aSkillThatNeedsToolsOrScriptsStaysInactive() = runTest {
        val catalog = SkillCatalog(Memory()).apply { load() }
        val tools = catalog.open("---\nname: Deploy\nallowed-tools:\n  - Bash\n---\nPublique.")
        val scripts = catalog.open("---\nname: Relatorio\n---\nRode `scripts/gerar.py` e envie.")
        assertEquals(listOf(SkillBlock.NeedsTools), tools.skill.blocks)
        assertEquals(listOf(SkillBlock.HasScripts), scripts.skill.blocks)
        assertTrue(catalog.install(tools))
        assertNotNull(catalog.find("deploy"))
        assertNull(catalog.usable(tools.skill.ref))
    }

    @Test
    fun changedContentNeverReusesTheInstalledVersion() = runTest {
        val catalog = SkillCatalog(Memory()).apply { load() }
        catalog.install(catalog.open(plain))
        val conflict = catalog.open(plain.replace("curtas", "longas"))
        assertEquals(2, conflict.installed!!.version)
        assertEquals(3, conflict.skill.version)
        assertFalse(conflict.unchanged)
        assertTrue(catalog.open(plain).unchanged)
    }

    @Test
    fun aBuiltInNameIsReservedAndEmptyTextIsRefused() = runTest {
        val catalog = SkillCatalog(Memory()).apply { load() }
        assertEquals(SkillImportResult.ReservedName, catalog.preview("---\nname: Grill Me\n---\nx", null))
        assertEquals(SkillImportResult.Empty, catalog.preview("  \n", null))
        assertEquals(SkillImportResult.Empty, catalog.preview("---\nname: X\n---\n", null))
    }

    @Test
    fun badFilesAreKeptAndNewerOnesAreNotOverwritten() = runTest {
        val broken = Memory("não é json".toByteArray())
        val recovered = SkillCatalog(broken).apply { load() }
        assertEquals(SkillCatalogStatus.Recovered, recovered.state.value.status)
        assertEquals(1, broken.quarantined)

        val bytes = "{\"schema\":9,\"skills\":[]}".toByteArray()
        val newer = Memory(bytes)
        val catalog = SkillCatalog(newer).apply { load() }
        assertFalse(catalog.install(catalog.open(plain)))
        assertTrue(bytes === newer.bytes)
    }

    @Test
    fun aFailedSaveKeepsThePreviousCatalog() = runTest {
        val file = Memory()
        val catalog = SkillCatalog(file).apply { load() }
        file.fail = true
        assertFalse(catalog.install(catalog.open(plain)))
        assertTrue(catalog.state.value.imported.isEmpty())
        file.fail = false
        assertTrue(catalog.install(catalog.open(plain)))
    }

    @Test
    fun newRequirementsInTheHeaderAreAChangeAndSecretsNeverReachTheFile() = runTest {
        val memory = Memory()
        val catalog = SkillCatalog(memory, { it.replace("SEGREDO", "***") }).apply { load() }
        assertTrue(catalog.install(catalog.open("---\nname: Tom\n---\nFale pouco. SEGREDO")))
        assertFalse("SEGREDO" in memory.bytes!!.decodeToString())
        assertTrue(catalog.open("---\nname: Tom\n---\nFale pouco. SEGREDO").unchanged)
        val tools = catalog.open("---\nname: Tom\nallowed-tools: Bash\n---\nFale pouco. SEGREDO")
        assertFalse(tools.unchanged)
        assertEquals(2, tools.skill.version)
        assertFalse(catalog.open("Rode assim:\n\n    perl helper\n").skill.compatible)
        assertFalse(catalog.open("Use `python3 -m x` antes.").skill.compatible)
        assertTrue(catalog.open("Escreva em português. Node é um ambiente; git é outro.").skill.compatible)
    }
}
