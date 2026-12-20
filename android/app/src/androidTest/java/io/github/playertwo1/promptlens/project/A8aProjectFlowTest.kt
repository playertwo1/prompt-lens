package io.github.playertwo1.promptlens.project

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Teste instrumentado CPA8a em pasta descartável no aparelho/emulador:
 * - Criar pasta e arquivo
 * - Editar dois arquivos, rejeitar um
 * - Simular conflito externo e restaurar o outro
 * - Demonstrar que revogar acesso interrompe a operação
 */
@RunWith(AndroidJUnit4::class)
class A8aProjectFlowTest {

    private lateinit var disposableRoot: File
    private lateinit var backupDir: File

    @Before
    fun setUp() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        disposableRoot = File(context.cacheDir, "cpa8a_disposable_${System.currentTimeMillis()}").apply {
            mkdirs()
        }
        backupDir = File(context.filesDir, "cpa8a_backups_${System.currentTimeMillis()}").apply {
            mkdirs()
        }
    }

    @After
    fun tearDown() {
        disposableRoot.deleteRecursively()
        backupDir.deleteRecursively()
    }

    private class LocalDirBackend(
        private val root: File,
        override val projectId: String = root.absolutePath,
    ) : ProjectTreeBackend {
        var accessGranted: Boolean = true
        override val isTreeAccessible: Boolean get() = accessGranted && root.exists()

        private fun resolve(relativePath: String): File {
            val target = if (relativePath.isEmpty()) root else File(root, relativePath)
            val canonicalRoot = root.canonicalPath
            val canonicalTarget = target.canonicalPath
            if (canonicalTarget != canonicalRoot && !canonicalTarget.startsWith("$canonicalRoot${File.separator}")) {
                throw ProjectPathTraversalException("Fora da árvore: $relativePath")
            }
            return target
        }

        override fun list(relativePath: String): List<ProjectEntry> {
            val dir = resolve(relativePath)
            return dir.listFiles()?.map { file ->
                val rel = if (relativePath.isEmpty()) file.name else "$relativePath/${file.name}"
                ProjectEntry(
                    relativePath = rel,
                    name = file.name,
                    isDirectory = file.isDirectory,
                    sizeBytes = if (file.isFile) file.length() else 0L,
                    isWritable = file.canWrite(),
                )
            } ?: emptyList()
        }

        override fun readBytes(relativePath: String, maxBytes: Int): ByteArray {
            val bytes = resolve(relativePath).readBytes()
            return if (bytes.size <= maxBytes) bytes else bytes.copyOf(maxBytes)
        }

        override fun isWritable(relativePath: String): Boolean = resolve(relativePath).canWrite()

        override fun createFolder(parentRelativePath: String, name: String): ProjectEntry {
            val dir = File(resolve(parentRelativePath), name)
            check(dir.mkdirs()) { "Falha ao criar pasta $name" }
            val rel = if (parentRelativePath.isEmpty()) name else "$parentRelativePath/$name"
            return ProjectEntry(rel, name, isDirectory = true, sizeBytes = 0L, isWritable = true)
        }

        override fun createFile(parentRelativePath: String, name: String, content: ByteArray): ProjectEntry {
            val file = File(resolve(parentRelativePath), name)
            file.writeBytes(content)
            val rel = if (parentRelativePath.isEmpty()) name else "$parentRelativePath/$name"
            return ProjectEntry(rel, name, isDirectory = false, sizeBytes = content.size.toLong(), isWritable = true)
        }

        override fun writeFile(relativePath: String, content: ByteArray) {
            resolve(relativePath).writeBytes(content)
        }
    }

    @Test
    fun cpa8a_fullFlowInDisposableFolder() {
        val backend = LocalDirBackend(disposableRoot)
        val store = ProjectStore(backend, FileProjectBackupStorage(backupDir))

        // 1. Criar pasta e arquivos
        store.createFolder("", "src")
        store.createFile("src", "App.kt", "fun run() = 1")
        store.createFile("src", "AppTest.kt", "fun testRun() = assert(run() == 1)")
        store.createFile("src", "Ignored.kt", "fun keep() = true")

        val appOrig = store.read("src/App.kt")
        val testOrig = store.read("src/AppTest.kt")
        val ignoredOrig = store.read("src/Ignored.kt")

        // 2. Propor alterações em dois arquivos + um terceiro rejeitado
        val changeset = store.proposeChange(
            sessionId = "sess-cpa8a",
            changes = listOf(
                FileChange("src/App.kt", appOrig.content, appOrig.sha256, "fun run() = 2", "corrige retorno"),
                FileChange("src/AppTest.kt", testOrig.content, testOrig.sha256, "fun testRun() = assert(run() == 2)", "inclui teste"),
                FileChange("src/Ignored.kt", ignoredOrig.content, ignoredOrig.sha256, "fun keep() = false", "rejeitado", rejected = true),
            ),
        )
        val binding = changeset.approvalBindingHash()

        // 3. Simular conflito externo em AppTest.kt antes de gravar
        File(disposableRoot, "src/AppTest.kt").writeText("fun testRun() = externalEdit()")

        val applyResult = store.applyChangeset(changeset, binding)
        assertTrue(applyResult is ApplyChangesResult.PartialFailure)
        val partial = applyResult as ApplyChangesResult.PartialFailure
        assertEquals("failed=${partial.failedFiles}", listOf("src/App.kt"), partial.appliedFiles)
        assertEquals(listOf("src/AppTest.kt"), partial.conflictedFiles)
        assertEquals("fun keep() = true", store.read("src/Ignored.kt").content)
        assertEquals("fun testRun() = externalEdit()", store.read("src/AppTest.kt").content)

        // 4. Restaurar App.kt a partir do backup
        val backup = partial.backups.single { it.relativePath == "src/App.kt" }
        val restoreResult = store.restoreBackup(backup)
        assertTrue(restoreResult is RestoreBackupResult.Restored)
        assertEquals("fun run() = 1", store.read("src/App.kt").content)

        // 5. Revogar acesso interrompe a operação
        backend.accessGranted = false
        val afterRevoke = store.applyChangeset(changeset, binding)
        assertTrue(afterRevoke is ApplyChangesResult.AccessRevoked)
    }
}
