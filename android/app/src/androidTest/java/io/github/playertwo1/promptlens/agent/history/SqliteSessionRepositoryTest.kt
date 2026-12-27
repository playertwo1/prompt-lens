package io.github.playertwo1.promptlens.agent.history

import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteException
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.ChatMessage
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.MessageState
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/** SQLite real do aparelho, em pasta descartável. Não toca o histórico do aplicativo. */
@RunWith(AndroidJUnit4::class)
class SqliteSessionRepositoryTest {
    private lateinit var dir: File
    private val file get() = File(dir, "teste.db")

    @Before
    fun setUp() {
        dir = File(InstrumentationRegistry.getInstrumentation().targetContext.cacheDir, "historico-${System.nanoTime()}")
        dir.mkdirs()
    }

    @After
    fun tearDown() {
        dir.deleteRecursively()
    }

    private fun session(id: String, project: String? = null, at: Long = 100, favorite: Boolean = false, vararg texts: String) = ChatSession(
        id = id, title = texts.firstOrNull().orEmpty(), account = AccountRef("simulado", "conta-a"), accountName = "Conta A",
        modelId = "m1", modelName = "M1",
        messages = texts.mapIndexed { i, t ->
            ChatMessage("$id-$i", if (i % 2 == 0) AgentRole.User else AgentRole.Assistant, t, MessageState.Completed, "r$i", createdAt = at)
        },
        revision = 0, activeRequestId = null, updatedAt = at, projectId = project, projectName = project, createdAt = at,
        favorite = favorite,
    )

    private fun SqliteSessionRepository.put(session: ChatSession) = save(session, session.messages.withIndex().toList())

    @Test
    fun reopensWithOrderMetadataAndMessages() {
        val stored = session("s1", "atlas", 200, true, "Ação é rápida", "resposta")
        SqliteSessionRepository(file).run {
            open()
            put(session("s0", at = 50, texts = arrayOf("antiga")))
            put(stored)
        }

        val again = SqliteSessionRepository(file)
        assertEquals(HistoryStatus.Ready, again.open())
        assertEquals(listOf("s1", "s0"), again.index().map { it.id })
        assertTrue(again.index().first().favorite)
        assertEquals("atlas", again.index().first().projectId)
        assertEquals(MessageState.Completed, again.index().first().lastState)
        assertEquals(stored.messages, again.messages("s1"))
    }

    @Test
    fun updatingTheSessionKeepsTheMessagesAndDeletingRemovesThem() {
        val repo = SqliteSessionRepository(file).apply { open() }
        val stored = session("s1", texts = arrayOf("a", "b"))
        repo.put(stored)
        repo.save(stored.copy(favorite = true), emptyList())
        assertEquals(2, repo.messages("s1").size)
        repo.delete("s1")
        assertTrue(repo.index().isEmpty())
        assertTrue(repo.messages("s1").isEmpty())
    }

    @Test
    fun searchIgnoresAccentsAndTreatsWildcardsAsText() {
        val repo = SqliteSessionRepository(file).apply { open() }
        repo.put(session("s1", texts = arrayOf("Configuração", "aumente 50% da área")))
        repo.put(session("s2", texts = arrayOf("outra", "500 itens")))
        assertEquals(setOf("s1"), repo.search("CONFIGURACAO"))
        assertEquals(setOf("s1"), repo.search("50%"))
        assertEquals(emptySet<String>(), repo.search("_utra"))
        assertEquals(setOf("s2"), repo.search("outra"))
    }

    @Test
    fun retentionSparesFavorites() {
        val repo = SqliteSessionRepository(file).apply { open() }
        repo.put(session("velha", at = 10, texts = arrayOf("a")))
        repo.put(session("favorita", at = 10, favorite = true, texts = arrayOf("a")))
        repo.put(session("nova", at = 1_000, texts = arrayOf("a")))
        repo.deleteOlderThan(500)
        assertEquals(setOf("favorita", "nova"), repo.index().map { it.id }.toSet())
    }

    @Test
    fun aLaterMigrationAddsColumnsWithoutTouchingOldRows() {
        val stored = session("s1", texts = arrayOf("a", "b"))
        SqliteSessionRepository(file).run {
            open()
            put(stored)
        }
        val newer = SqliteSessionRepository(file, SqliteSessionRepository.MIGRATIONS + listOf(listOf("ALTER TABLE sessions ADD COLUMN extra TEXT")))
        assertEquals(HistoryStatus.Ready, newer.open())
        assertEquals(stored.messages, newer.messages("s1"))
    }

    @Test
    fun aFailedMigrationRollsBackAndKeepsTheFile() {
        val stored = session("s1", texts = arrayOf("a"))
        SqliteSessionRepository(file).run {
            open()
            put(stored)
        }
        val broken = SqliteSessionRepository(
            file,
            SqliteSessionRepository.MIGRATIONS + listOf(listOf("ALTER TABLE sessions ADD COLUMN extra TEXT", "ISTO NÃO É SQL")),
        )
        assertEquals(HistoryStatus.Unreadable, broken.open())
        assertEquals(listOf("teste.db"), dir.list()!!.filterNot { it.endsWith("-journal") })
        val again = SqliteSessionRepository(file)
        assertEquals(HistoryStatus.Ready, again.open())
        assertEquals(stored.messages, again.messages("s1"))
    }

    @Test
    fun aNewerFileIsNotTouched() {
        SqliteSessionRepository(file).run {
            open()
            put(session("s1", texts = arrayOf("a")))
        }
        SQLiteDatabase.openDatabase(file.path, null, SQLiteDatabase.OPEN_READWRITE).use { it.version = 99 }
        val before = file.readBytes()
        assertEquals(HistoryStatus.NewerVersion, SqliteSessionRepository(file).open())
        assertArrayEquals(before, file.readBytes())
    }

    @Test
    fun aCorruptFileIsSetAsideNotDeleted() {
        val garbage = ByteArray(8_192) { (it * 31).toByte() }
        file.writeBytes(garbage)
        val repo = SqliteSessionRepository(file)
        assertEquals(HistoryStatus.Quarantined, repo.open())
        assertArrayEquals(garbage, File(dir, "teste.db.ilegivel.1").readBytes())
        repo.put(session("s1", texts = arrayOf("a")))
        assertEquals(1, repo.index().size)
    }

    @Test
    fun aFullDatabaseFailsTheWholeSaveAndKeepsWhatWasThere() {
        val repo = SqliteSessionRepository(file).apply { open() }
        val stored = session("s1", texts = arrayOf("a", "b"))
        repo.put(stored)
        // Limite real de páginas do SQLite: o mesmo erro de disco cheio.
        val db = SqliteSessionRepository::class.java.getDeclaredField("db").apply { isAccessible = true }.get(repo) as SQLiteDatabase
        db.setMaximumSize(db.pageSize * (file.length() / db.pageSize + 2))
        val huge = session("s2", texts = arrayOf("x".repeat(400_000)))
        // O SQLite desfaz a transação sozinho ao encher, e o tipo exato do erro varia com isso.
        assertThrows(SQLiteException::class.java) { repo.put(huge) }
        assertEquals(listOf("s1"), repo.index().map { it.id })
        assertEquals(stored.messages, repo.messages("s1"))
        assertFalse("s2" in repo.search("x"))
        // Com espaço de novo, a mesma conexão volta a gravar.
        db.setMaximumSize(1L shl 30)
        repo.put(huge)
        assertEquals(huge.messages, repo.messages("s2"))
    }

    @Test
    fun anErrorThatIsNotCorruptionLeavesTheFileInPlace() {
        // Uma pasta no lugar do arquivo: o SQLite não consegue abrir, mas nada está corrompido.
        file.mkdirs()
        assertEquals(HistoryStatus.Unreadable, SqliteSessionRepository(file).open())
        assertEquals(listOf("teste.db"), dir.list()!!.toList())
    }

    @Test
    fun anUnreadableRowKeepsItsPlaceAndIsNotOverwritten() {
        val repo = SqliteSessionRepository(file).apply { open() }
        val stored = session("s1", texts = arrayOf("a", "b", "c"))
        repo.put(stored)
        val db = SqliteSessionRepository::class.java.getDeclaredField("db").apply { isAccessible = true }.get(repo) as SQLiteDatabase
        db.execSQL("UPDATE messages SET data = '{\"formato\":\"outro\"}' WHERE seq = 1")
        val read = repo.messages("s1")
        assertEquals(3, read.size)
        assertEquals("c", read[2].text)
        val next = ChatMessage("s1-3", AgentRole.User, "d", MessageState.Completed, "r3")
        repo.save(stored.copy(messages = read + next), listOf(IndexedValue(3, next)))
        assertEquals(listOf("a", "", "c", "d"), repo.messages("s1").map { it.text })
    }
}
