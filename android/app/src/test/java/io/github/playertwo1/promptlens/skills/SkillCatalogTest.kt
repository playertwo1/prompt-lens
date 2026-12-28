package io.github.playertwo1.promptlens.skills

import io.github.playertwo1.promptlens.library.LibraryFile
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException

class SkillCatalogTest {
    private class Memory(var bytes: ByteArray? = null) : LibraryFile {
        var fail = false
        var quarantined = 0
        override fun read() = bytes
        override fun write(bytes: ByteArray) {
            if (fail) throw IOException("cheio") else this.bytes = bytes
        }
        override fun quarantine(): Boolean {
            quarantined++
            bytes = null
            return true
        }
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

    @Test
    fun digestIs16HexOfNormalizedLfAndPreviousKeepsOnlyLastReplacedVersion() = runTest {
        // Os mesmos valores estão no teste do Rust: as duas plataformas gravam o mesmo digest.
        assertEquals("8b1a9fdfbb62a2f6", BuiltInSkills.all.first { it.id == BuiltInSkills.QUESTIONNAIRE }.digest)
        assertEquals("2267c45438736f05", BuiltInSkills.all.first { it.id == BuiltInSkills.GRILL_ME }.digest)
        assertEquals("273c8c31811598ff", BuiltInSkills.all.first { it.id == BuiltInSkills.ASSESS }.digest)
        assertEquals("92e03513a8b901b4", BuiltInSkills.all.first { it.id == BuiltInSkills.INVESTIGATE_BUG }.digest)
        assertEquals("4aee46e9dd52295c", BuiltInSkills.all.first { it.id == BuiltInSkills.QUALITY_REVIEW }.digest)
        val plan = BuiltInSkills.all.first { it.id == BuiltInSkills.PLAN }
        assertEquals(2, plan.version)
        assertEquals("a8694456c61613e3", plan.digest)
        assertEquals(16, skillDigest("linha 1\nlinha 2").length)
        assertEquals(skillDigest("linha 1\nlinha 2"), skillDigest("linha 1\r\nlinha 2"))
        assertTrue(skillDigest("abc").all { it in '0'..'9' || it in 'a'..'f' })

        val file = Memory()
        val catalog = SkillCatalog(file).apply { load() }
        val v1 = catalog.open("---\nname: Tom\nversion: 1\n---\nVersão um.")
        assertTrue(catalog.install(v1))
        assertNull(catalog.findPrevious("tom"))
        assertFalse("\"previous\"" in file.bytes!!.decodeToString())

        val v2 = catalog.open("---\nname: Tom\nversion: 2\n---\nVersão dois.")
        assertTrue(catalog.install(v2))
        assertEquals(1, catalog.findPrevious("tom")!!.version)
        assertEquals(v1.skill.digest, catalog.findPrevious("tom")!!.digest)
        assertTrue("\"previous\"" in file.bytes!!.decodeToString())

        // Recarregar do disco preserva previous e resolve v1 como Changed com previous disponível.
        val reloaded = SkillCatalog(file).apply { load() }
        val res = reloaded.resolve(v1.skill.ref, pinned = false)
        assertTrue(res is SkillResolution.Changed)
        assertEquals(v1.skill.digest, (res as SkillResolution.Changed).previous!!.digest)
        val pinned = reloaded.resolve(v1.skill.ref, pinned = true)
        assertTrue(pinned is SkillResolution.Matched && pinned.usingPrevious && pinned.skill.instructions == "Versão um.")

        // Sem digest -> UnknownVersion.
        assertTrue(reloaded.resolve(SkillRef("tom", 1, digest = null)) is SkillResolution.UnknownVersion)

        // Instalar v3 substitui previous para v2 (no máximo uma anterior por id).
        val v3 = reloaded.open("---\nname: Tom\nversion: 3\n---\nVersão três.")
        assertTrue(reloaded.install(v3))
        assertEquals(2, reloaded.findPrevious("tom")!!.version)
        val staleV1 = reloaded.resolve(v1.skill.ref, pinned = true)
        assertTrue(staleV1 is SkillResolution.Changed && staleV1.previous == null)

        // Remover a skill remove também a anterior.
        assertTrue(reloaded.remove("tom"))
        assertNull(reloaded.find("tom"))
        assertNull(reloaded.findPrevious("tom"))
        assertEquals(SkillResolution.Unavailable, reloaded.resolve(v3.skill.ref))
    }
}
