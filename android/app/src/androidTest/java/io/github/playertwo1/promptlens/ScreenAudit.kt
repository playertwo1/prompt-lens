package io.github.playertwo1.promptlens

import android.content.Context
import android.content.ContextWrapper
import android.content.SharedPreferences
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertTrue

/** Arquivos e preferências só do teste; o app instalado não é tocado. */
internal class IsolatedContext(base: Context, private val name: String) : ContextWrapper(base) {
    private val root = File(base.cacheDir, "teste-$name")
    private val prefs = mutableSetOf<String>()

    override fun getApplicationContext(): Context = this
    override fun getFilesDir(): File = File(root, "files").apply { mkdirs() }
    override fun getNoBackupFilesDir(): File = File(root, "no_backup").apply { mkdirs() }
    override fun getCacheDir(): File = File(root, "cache").apply { mkdirs() }

    override fun getSharedPreferences(name: String, mode: Int): SharedPreferences {
        val own = "teste_${this.name}_$name"
        prefs += own
        return super.getSharedPreferences(own, mode)
    }

    fun clear() {
        prefs.forEach { baseContext.deleteSharedPreferences(it) }
        root.deleteRecursively()
    }
}

internal fun SemanticsNode.spokenNames(): List<String> =
    config.getOrNull(SemanticsProperties.Text).orEmpty().map { it.text } +
        config.getOrNull(SemanticsProperties.ContentDescription).orEmpty() +
        listOfNotNull(config.getOrNull(SemanticsProperties.EditableText)?.text)

/** O que o leitor de tela anuncia: todo controle tem nome e, se não estiver cortado pela rolagem, 48 dp de toque. */
internal fun ComposeTestRule.auditControls() {
    waitForIdle()
    val min = with(density) { 48.dp.toPx() } - 1f
    val problems = onAllNodes(hasClickAction()).fetchSemanticsNodes().mapNotNull { node ->
        val names = node.spokenNames()
        val whole = node.boundsInRoot.height >= node.size.height - 1f && node.boundsInRoot.width >= node.size.width - 1f
        val touch = node.touchBoundsInRoot
        when {
            names.all { it.isBlank() } -> "sem nome: ${node.config}"
            whole && (touch.height < min || touch.width < min) -> "alvo pequeno ${touch.width}x${touch.height}: $names"
            else -> null
        }
    }
    assertTrue(problems.joinToString("\n"), problems.isEmpty())
}
