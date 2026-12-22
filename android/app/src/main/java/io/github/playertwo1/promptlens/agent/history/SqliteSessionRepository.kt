package io.github.playertwo1.promptlens.agent.history

import android.content.ContentValues
import android.database.DatabaseErrorHandler
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteDatabaseCorruptException
import android.database.sqlite.SQLiteException
import io.github.playertwo1.promptlens.agent.ChatMessage
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.MessageState
import java.io.File

/**
 * Histórico em SQLite, em [file] (pasta privada e fora de backup). A versão do esquema é a quantidade de
 * [migrations] aplicadas: cada uma só acrescenta, roda uma vez e em transação.
 *
 * O tratador padrão do Android apaga um banco corrompido. Aqui ele é separado com outro nome, nunca apagado.
 */
class SqliteSessionRepository(
    private val file: File,
    private val migrations: List<List<String>> = MIGRATIONS,
) : SessionRepository {
    private lateinit var db: SQLiteDatabase

    override fun open(): HistoryStatus {
        file.parentFile?.mkdirs()
        return try {
            connect()
        } catch (corrupt: SQLiteDatabaseCorruptException) {
            closeQuietly()
            if (!quarantine()) return HistoryStatus.Unreadable
            if (connect() == HistoryStatus.Ready) HistoryStatus.Quarantined else HistoryStatus.Unreadable
        } catch (failure: SQLiteException) {
            // Disco cheio, arquivo ocupado ou erro de leitura: o conteúdo pode estar bom e fica onde está.
            closeQuietly()
            HistoryStatus.Unreadable
        }
    }

    private fun connect(): HistoryStatus {
        db = SQLiteDatabase.openDatabase(
            file.path,
            null,
            SQLiteDatabase.OPEN_READWRITE or SQLiteDatabase.CREATE_IF_NECESSARY,
            DatabaseErrorHandler { /* não apaga: a exceção segue e open() separa o arquivo */ },
        )
        if (db.version > migrations.size) {
            db.close()
            return HistoryStatus.NewerVersion
        }
        db.setForeignKeyConstraintsEnabled(true)
        // Uma migração que falha é erro do aplicativo, não arquivo ruim: a transação volta e nada é separado.
        try {
            while (db.version < migrations.size) {
                val step = db.version
                db.inTransaction {
                    migrations[step].forEach(::execSQL)
                    version = step + 1
                }
            }
        } catch (failure: SQLiteException) {
            if (!db.isDatabaseIntegrityOk) throw SQLiteDatabaseCorruptException()
            db.close()
            return HistoryStatus.Unreadable
        }
        // Lê de verdade uma linha: um cabeçalho válido pode esconder páginas ilegíveis.
        db.rawQuery("SELECT id FROM sessions LIMIT 1", null).use { it.moveToFirst() }
        return HistoryStatus.Ready
    }

    private fun closeQuietly() {
        if (::db.isInitialized) runCatching { db.close() }
    }

    private fun quarantine(): Boolean {
        val target = generateSequence(1) { it + 1 }
            .map { File(file.parentFile, "${file.name}.ilegivel.$it") }
            .first { !it.exists() }
        // Os auxiliares acompanham o arquivo: o diário pode conter turnos ainda não consolidados.
        listOf("-journal", "-wal", "-shm").forEach { suffix ->
            File(file.path + suffix).takeIf(File::exists)?.renameTo(File(target.path + suffix))
        }
        return file.renameTo(target)
    }

    override fun index(): List<ChatSession> =
        db.rawQuery("SELECT data, last_state FROM sessions ORDER BY updated_at DESC", null).use { rows ->
            buildList {
                while (rows.moveToNext()) {
                    // Registro que esta versão não entende continua no banco, só não aparece na lista.
                    val session = (SessionCodec.decodeMeta(rows.getString(0)) as? Decoded.Ok)?.value ?: continue
                    add(session.copy(storedLastState = SessionCodec.decodeState(rows.getString(1))))
                }
            }
        }

    /** A posição na lista é a posição gravada: uma linha ilegível vira marcador e nunca é sobrescrita. */
    override fun messages(sessionId: String): List<ChatMessage> =
        db.rawQuery("SELECT seq, data FROM messages WHERE session_id = ? ORDER BY seq", arrayOf(sessionId)).use { rows ->
            buildList {
                while (rows.moveToNext()) {
                    val seq = rows.getInt(0)
                    while (size < seq) add(unreadable(size))
                    add(SessionCodec.decodeMessage(rows.getString(1)) ?: unreadable(seq))
                }
            }
        }

    private fun unreadable(seq: Int) = ChatMessage(
        id = "ilegivel-$seq",
        role = AgentRole.Assistant,
        text = "",
        state = MessageState.Cancelled(byAccountDisconnect = false),
        requestId = null,
    )

    override fun save(session: ChatSession, changed: List<IndexedValue<ChatMessage>>) = db.inTransaction {
        val values = ContentValues().apply {
            put("project_id", session.projectId)
            put("provider_id", session.account.providerId)
            put("account_id", session.account.accountId)
            put("updated_at", session.updatedAt)
            put("favorite", if (session.favorite) 1 else 0)
            put("last_state", session.lastState?.let(SessionCodec::encodeState))
            put("title_fold", foldForSearch(session.title))
            put("data", SessionCodec.encodeMeta(session))
        }
        // UPDATE antes de INSERT: um REPLACE apagaria as mensagens em cascata.
        if (update("sessions", values, "id = ?", arrayOf(session.id)) == 0) {
            values.put("id", session.id)
            insertOrThrow("sessions", null, values)
        }
        changed.forEach { (seq, message) ->
            insertWithOnConflict(
                "messages",
                null,
                ContentValues().apply {
                    put("session_id", session.id)
                    put("seq", seq)
                    put("fold", foldForSearch(message.text))
                    put("data", SessionCodec.encodeMessage(message))
                },
                SQLiteDatabase.CONFLICT_REPLACE,
            ).also { if (it == -1L) throw SQLiteException("mensagem não gravada") }
        }
    }

    override fun delete(sessionId: String) {
        db.delete("sessions", "id = ?", arrayOf(sessionId))
    }

    override fun deleteOlderThan(cutoff: Long) {
        db.delete("sessions", "favorite = 0 AND updated_at < ?", arrayOf(cutoff.toString()))
    }

    override fun search(query: String): Set<String> {
        val pattern = "%" + foldForSearch(query.trim()).replace(Regex("([\\\\%_])"), "\\\\$1") + "%"
        return db.rawQuery(
            """
            SELECT id FROM sessions WHERE title_fold LIKE ? ESCAPE '\'
            UNION SELECT session_id FROM messages WHERE fold LIKE ? ESCAPE '\'
            """.trimIndent(),
            arrayOf(pattern, pattern),
        ).use { rows ->
            buildSet { while (rows.moveToNext()) add(rows.getString(0)) }
        }
    }

    private fun SQLiteDatabase.inTransaction(block: SQLiteDatabase.() -> Unit) {
        beginTransaction()
        try {
            block()
            setTransactionSuccessful()
        } finally {
            endTransaction()
        }
    }

    companion object {
        const val FILE_NAME = "conversas.db"

        val MIGRATIONS: List<List<String>> = listOf(
            listOf(
                """
                CREATE TABLE sessions (
                    id TEXT PRIMARY KEY NOT NULL,
                    project_id TEXT,
                    provider_id TEXT NOT NULL,
                    account_id TEXT NOT NULL,
                    updated_at INTEGER NOT NULL,
                    favorite INTEGER NOT NULL DEFAULT 0,
                    last_state TEXT,
                    title_fold TEXT NOT NULL,
                    data TEXT NOT NULL
                )
                """,
                "CREATE INDEX sessions_project ON sessions(project_id, updated_at)",
                "CREATE INDEX sessions_account ON sessions(provider_id, account_id, updated_at)",
                "CREATE INDEX sessions_updated ON sessions(updated_at)",
                """
                CREATE TABLE messages (
                    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                    seq INTEGER NOT NULL,
                    fold TEXT NOT NULL,
                    data TEXT NOT NULL,
                    PRIMARY KEY (session_id, seq)
                )
                """,
            ),
        )
    }
}
