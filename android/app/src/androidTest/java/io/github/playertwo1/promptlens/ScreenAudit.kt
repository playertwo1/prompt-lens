package io.github.playertwo1.promptlens

import android.content.Context
import android.content.ContextWrapper
import android.content.SharedPreferences
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.text.TextLayoutResult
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

/**
 * Nada passa da largura da tela nem tem letra cortada. Conteúdo dentro de rolagem horizontal pode
 * passar da borda; texto que termina em reticências é devolvido para conferência, não reprovado.
 */
internal fun ComposeTestRule.auditWidth(): List<String> {
    waitForIdle()
    val width = onRoot().fetchSemanticsNode().size.width
    val all = onAllNodes(SemanticsMatcher("todos") { true }, useUnmergedTree = true).fetchSemanticsNodes()
    val shortened = mutableListOf<String>()
    val problems = all.mapNotNull { node ->
        val x = node.positionInRoot.x
        val layout = node.textLayout()
        when {
            node.size.width == 0 || node.scrollsSideways() -> null
            x < -1f || x + node.size.width > width + 1f -> "fora da tela ($x a ${x + node.size.width} de $width): ${node.spokenNames()}"
            layout == null -> null
            (0 until layout.lineCount).any(layout::isLineEllipsized) -> null.also { shortened += node.spokenNames() }
            layout.hasVisualOverflow -> "letra cortada: ${node.spokenNames()}"
            else -> null
        }
    }
    assertTrue(problems.joinToString("\n"), problems.isEmpty())
    return shortened
}

private fun SemanticsNode.textLayout(): TextLayoutResult? {
    val out = mutableListOf<TextLayoutResult>()
    config.getOrNull(SemanticsActions.GetTextLayoutResult)?.action?.invoke(out)
    return out.firstOrNull()
}

private fun SemanticsNode.scrollsSideways(): Boolean =
    generateSequence(this) { it.parent }.any { it.config.getOrNull(SemanticsProperties.HorizontalScrollAxisRange) != null }
