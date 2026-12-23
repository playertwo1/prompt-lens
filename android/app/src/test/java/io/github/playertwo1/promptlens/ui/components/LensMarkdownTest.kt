package io.github.playertwo1.promptlens.ui.components

import androidx.compose.ui.text.font.FontWeight
import io.github.playertwo1.promptlens.ui.editor.parseResultSections
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class LensMarkdownTest {
    @Test
    fun nestedListsKeepDepthAndNumbers() {
        val blocks = parseMarkdown("1. **Lista**\n   - Depende de: nada\n   - Testar: abrir\n     e fechar\n2. Placar")
        assertEquals(
            listOf(
                MdBlock.Item("1.", 0, "**Lista**"),
                MdBlock.Item("•", 1, "Depende de: nada"),
                MdBlock.Item("•", 1, "Testar: abrir e fechar"),
                MdBlock.Item("2.", 0, "Placar"),
            ),
            blocks,
        )
    }

    @Test
    fun interviewBulletsBecomeAList() {
        assertEquals(listOf(MdBlock.Paragraph("Quem faz?"), MdBlock.Item("•", 0, "Rodízio: reveza")), parseMarkdown("Quem faz?\n• Rodízio: reveza"))
    }

    @Test
    fun codeKeepsMarksAndOpenFenceRunsToTheEnd() {
        assertEquals(
            listOf(MdBlock.Paragraph("Veja:"), MdBlock.Code("# comentário\n\nval a = b ** c"), MdBlock.Paragraph("Fim")),
            parseMarkdown("Veja:\n```kotlin\n# comentário\n\nval a = b ** c\n```\nFim"),
        )
        assertEquals(listOf(MdBlock.Code("val a = 1")), parseMarkdown("```\nval a = 1"))
    }

    @Test
    fun tableRowsAlwaysHaveTheHeaderSize() {
        val table = parseMarkdown("| A | B |\n|---|:-:|\n| 1 |\n| 2 | 3 | 4 |\n\nDepois")
        assertEquals(
            listOf(MdBlock.Table(listOf(listOf("A", "B"), listOf("1", ""), listOf("2", "3"))), MdBlock.Paragraph("Depois")),
            table,
        )
    }

    @Test
    fun inlineMarksDisappearButNamesAndMathStay() {
        val text = inlineMarkdown("Use **meta *igual*** e `a**b`, não snake_case_aqui nem 2 * 3 * 4. [Guia](https://exemplo.com)")
        assertEquals("Use meta igual e a**b, não snake_case_aqui nem 2 * 3 * 4. Guia (https://exemplo.com)", text.text)
        assertTrue(text.spanStyles.any { it.item.fontWeight == FontWeight.Bold })
        assertEquals("def __init__(self)", inlineMarkdown("def __init__(self)").text)
        assertEquals("sobra ** solta", inlineMarkdown("sobra ** solta").text)
    }

    @Test
    fun previewCutsBetweenWords() {
        assertEquals("Regra: curta", previewLine("\n**Regra:** curta\noutra"))
        val long = previewLine("**Regra:** cada tarefa vale pontos e, no fim da semana, todos precisam ter a mesma quantidade.")
        assertEquals("Regra: cada tarefa vale pontos e, no fim da semana, todos precisam ter a mesma…", long)
    }

    @Test
    fun documentTitleHasNoNumberAndHeadingsOwnTheirBody() {
        val sections = parseResultSections("# Plano\n\n## Objetivo\n\nTexto\n\n### Detalhe\n\n- a\n\n## Entregas\n\n1. b")
        assertEquals(listOf("Plano", "Objetivo", "Entregas"), sections.map { it.heading })
        assertEquals(listOf(true, false, false), sections.map { it.title })
        assertEquals(3, sections[1].blocks.size)
    }

    @Test
    fun plainTextStillUsesTheFirstLineAsHeading() {
        val sections = parseResultSections("Objetivo\nDividir tarefas\n\nUma frase solta e simples.")
        assertEquals(listOf("Objetivo", null), sections.map { it.heading })
    }
}
