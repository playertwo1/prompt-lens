package io.github.playertwo1.promptlens.library

import io.github.playertwo1.promptlens.core.DeliveryMode
import io.github.playertwo1.promptlens.core.QuickLibrary
import io.github.playertwo1.promptlens.core.QuickPrompt
import io.github.playertwo1.promptlens.core.QuickPromptRevision
import io.github.playertwo1.promptlens.core.QuickScope
import io.github.playertwo1.promptlens.core.Rule
import io.github.playertwo1.promptlens.core.StarterLanguage
import io.github.playertwo1.promptlens.core.starterPack
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException

@OptIn(ExperimentalCoroutinesApi::class)
class LibraryStoreTest {

    /** Arquivo em memória. [quarantined] guarda o conteúdo movido para quarentena. */
    private class MemoryFile(var bytes: ByteArray? = null, var readError: Boolean = false) : LibraryFile {
        var writes = 0
        var quarantined: ByteArray? = null

        override fun read(): ByteArray? {
            if (readError) throw IOException("leitura falhou")
            return bytes
        }

        override fun write(bytes: ByteArray) {
            writes++
            this.bytes = bytes
        }

        override fun quarantine(): Boolean {
            quarantined = bytes
            bytes = null
            return true
        }
    }

    private fun prompt(id: String, slot: Int?, scope: QuickScope = QuickScope.Global) = QuickPrompt(
        id = id,
        title = "Título $id",
        text = "Texto de $id",
        scope = scope,
        pinSlot = slot,
        deliveryMode = DeliveryMode.SEND,
        updatedAt = 42L,
    )

    @Test
    fun roundTripKeepsPromptsSlotsScopesAndRules() {
        val quick = QuickLibrary(
            prompts = listOf(
                prompt("a", slot = 1),
                prompt("b", slot = null, scope = QuickScope.project("/projetos/atlas")),
            ),
        )
        val rules = listOf(Rule(id = "r1", text = "Responda em português", enabled = false))
        val store = LibraryStore(MemoryFile())
        assertTrue(store.save(quick, rules))

        val loaded = store.load() as LoadResult.Loaded
        assertEquals(quick.prompts, loaded.quick.prompts)
        assertEquals(rules, loaded.rules)
    }

    @Test
    fun missingFileLoadsAsMissing() {
        assertEquals(LoadResult.Missing, LibraryStore(MemoryFile()).load())
    }

    @Test
    fun corruptFileIsQuarantinedNotDeleted() {
        val file = MemoryFile(bytes = "{ isto não é json".toByteArray())
        val result = LibraryStore(file).load()
        assertEquals(LoadResult.Corrupt(quarantined = true), result)
        val moved = file.quarantined
        assertNotNull(moved)
        assertEquals("{ isto não é json", String(moved!!, Charsets.UTF_8))
        assertEquals(null, file.bytes)
    }

    @Test
    fun wrongFieldTypeIsCorrupt() {
        val file = MemoryFile(bytes = """{"schema":1,"quick":{"folders":[],"prompts":[{"id":5}]},"rules":[]}""".toByteArray())
        assertEquals(LoadResult.Corrupt(quarantined = true), LibraryStore(file).load())
    }

    @Test
    fun futureSchemaIsReportedAndNotOverwritten() {
        val future = """{"schema":99,"quick":{"folders":[],"prompts":[]},"rules":[]}""".toByteArray()
        val file = MemoryFile(bytes = future)
        assertEquals(LoadResult.FutureVersion(99), LibraryStore(file).load())
        assertEquals(null, file.quarantined)
        assertTrue(file.bytes.contentEquals(future))
    }

    @Test
    fun readFailureIsReported() {
        assertEquals(LoadResult.ReadFailed, LibraryStore(MemoryFile(readError = true)).load())
    }

    @Test
    fun loadSanitizesDuplicateSlots() {
        val twoOnSlotOne = """
            {"schema":1,"quick":{"folders":[],"prompts":[
              {"id":"a","title":"A","text":"x","folderId":null,"icon":"","color":"","scope":{"kind":"global"},"pinSlot":1,"trigger":null,"confirm2Clicks":false,"deliveryMode":"INSERT","updatedAt":1},
              {"id":"b","title":"B","text":"y","folderId":null,"icon":"","color":"","scope":{"kind":"global"},"pinSlot":1,"trigger":null,"confirm2Clicks":false,"deliveryMode":"INSERT","updatedAt":2}
            ]},"rules":[]}
        """.trimIndent().toByteArray()
        val loaded = LibraryStore(MemoryFile(bytes = twoOnSlotOne)).load() as LoadResult.Loaded
        assertEquals(listOf("a", "b"), loaded.quick.prompts.map { it.id })
        assertEquals(listOf(1, null), loaded.quick.prompts.map { it.pinSlot })
    }

    @Test
    fun repositoryWritesOnlyAfterLoadAndKeepsFutureFileUntouched() = runTest {
        val future = """{"schema":7,"quick":{"folders":[],"prompts":[]},"rules":[]}""".toByteArray()
        val file = MemoryFile(bytes = future)
        val repo = LibraryRepository(LibraryStore(file), scope = this, ioDispatcher = kotlinx.coroutines.Dispatchers.Unconfined)
        repo.load()
        assertEquals(LibraryStatus.UnsupportedVersion, repo.state.value.status)

        assertFalse(repo.saveRule(null, "nova regra"))
        assertTrue(file.bytes.contentEquals(future))
        assertEquals(0, file.writes)
    }

    @Test
    fun repositoryCreatesEditsAndDeletesRulesAndPrompts() = runTest {
        val file = MemoryFile()
        val repo = LibraryRepository(
            LibraryStore(file),
            scope = this,
            ioDispatcher = kotlinx.coroutines.Dispatchers.Unconfined,
            now = { 100L },
            newId = { "novo-${++counter}" },
        )
        repo.load()

        assertEquals("novo-1", repo.savePrompt(null, "Revisar", "Revise o diff"))
        assertTrue(repo.pinPrompt("novo-1", 3))
        assertEquals(3, repo.state.value.quick.prompts.single().pinSlot)
        assertEquals("novo-1", repo.savePrompt("novo-1", "Revisar tudo", "Revise o diff inteiro"))
        assertEquals(3, repo.state.value.quick.prompts.single().pinSlot)
        assertFalse(repo.pinPrompt("novo-1", 9))

        assertTrue(repo.saveRule(null, "  Sempre responda em português  "))
        val rule = repo.state.value.rules.single()
        assertEquals("Sempre responda em português", rule.text)
        assertTrue(repo.setRuleEnabled(rule.id, false))
        assertFalse(repo.state.value.rules.single().enabled)
        assertTrue(repo.deleteRule(rule.id))
        assertTrue(repo.state.value.rules.isEmpty())

        assertTrue(repo.deletePrompt("novo-1"))
        assertTrue(repo.state.value.quick.prompts.isEmpty())
        assertTrue(file.writes >= 6)
        assertTrue(file.bytes != null)
    }

    @Test
    fun firstUseSeedsStarterPackAndRestoreKeepsWhatTheUserHas() = runTest {
        val file = MemoryFile()
        fun repo() = LibraryRepository(
            LibraryStore(file),
            scope = this,
            ioDispatcher = kotlinx.coroutines.Dispatchers.Unconfined,
            now = { 100L },
            newId = { "novo-${++counter}" },
            starterLanguage = { StarterLanguage.PT_BR },
        )
        val expected = starterPack(StarterLanguage.PT_BR, 100L).prompts.map { it.id }

        // Primeiro uso: o pacote inteiro, com os atalhos de contexto.
        val first = repo().also { it.load() }
        assertEquals(expected, first.state.value.quick.prompts.map { it.id })
        assertTrue("ctx-questionar-ideia" in expected)
        assertFalse(first.restoreStarterPack())

        // Quem apagou ou editou não é contrariado ao reabrir.
        assertTrue(first.deletePrompt("ctx-questionar-ideia"))
        assertTrue(first.deletePrompt("starter-fix-bug"))
        assertNotNull(first.savePrompt("starter-review-diff", "Meu título", "Meu texto"))
        val own = first.savePrompt(null, "Meu prompt", "Texto")!!
        assertTrue(first.pinPrompt(own, 1))
        val second = repo().also { it.load() }
        assertTrue(second.state.value.quick.prompts.none { it.id == "ctx-questionar-ideia" })

        // Restaurar traz só o que falta, sem trocar o texto editado nem tirar o slot ocupado.
        assertTrue(second.restoreStarterPack())
        val after = second.state.value.quick.prompts.associateBy { it.id }
        assertEquals(expected.toSet() + own, after.keys)
        assertEquals("Meu texto", after.getValue("starter-review-diff").text)
        assertEquals(1, after.getValue(own).pinSlot)
        assertEquals(null, after.getValue("starter-fix-bug").pinSlot)
    }

    @Test
    fun blankRuleIsRefused() = runTest {
        val repo = LibraryRepository(LibraryStore(MemoryFile()), scope = this, ioDispatcher = kotlinx.coroutines.Dispatchers.Unconfined)
        repo.load()
        assertFalse(repo.saveRule(null, "   "))
    }

    @Test
    fun revisionsRoundTripAndOmitWhenEmpty() {
        val emptyPrompt = prompt("a", slot = null)
        val file = MemoryFile()
        val store = LibraryStore(file)
        assertTrue(store.save(QuickLibrary(prompts = listOf(emptyPrompt)), emptyList()))
        assertFalse(String(file.bytes!!, Charsets.UTF_8).contains("\"revisions\""))

        val withRev = emptyPrompt.copy(
            revisions = listOf(
                QuickPromptRevision(savedAt = 10L, title = "Antigo", text = "Texto antigo"),
            ),
        )
        assertTrue(store.save(QuickLibrary(prompts = listOf(withRev)), emptyList()))
        assertTrue(String(file.bytes!!, Charsets.UTF_8).contains("\"revisions\""))
        val loaded = store.load() as LoadResult.Loaded
        assertEquals(listOf(withRev), loaded.quick.prompts)
    }

    @Test
    fun repositoryRecordsRevisionsSkipsPinOnlyAndRestoresNonDestructively() = runTest {
        var clock = 100L
        val file = MemoryFile()
        val repo = LibraryRepository(
            LibraryStore(file),
            scope = this,
            ioDispatcher = kotlinx.coroutines.Dispatchers.Unconfined,
            now = { clock },
            newId = { "rev-${++counter}" },
        )
        repo.load()

        val id = repo.savePrompt(null, "V1", "First text")!!
        clock = 200L
        assertTrue(repo.pinPrompt(id, 2))
        assertTrue(repo.state.value.quick.prompts.single().revisions.isEmpty())

        clock = 300L
        assertEquals(id, repo.savePrompt(id, "V2", "Second text"))
        val afterEdit = repo.state.value.quick.prompts.single()
        assertEquals(1, afterEdit.revisions.size)
        assertEquals(QuickPromptRevision(savedAt = 200L, title = "V1", text = "First text"), afterEdit.revisions.single())

        clock = 400L
        val restored = repo.restorePromptRevision(id, 0)
        assertNotNull(restored)
        assertEquals("V1", restored!!.title)
        assertEquals("First text", restored.text)
        assertEquals(2, restored.revisions.size)
        assertEquals(QuickPromptRevision(savedAt = 300L, title = "V2", text = "Second text"), restored.revisions[1])
    }

    private var counter = 0
}
