package io.github.playertwo1.promptlens

import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.playertwo1.promptlens.core.clarifyQuestions
import io.github.playertwo1.promptlens.editor.Attachment
import io.github.playertwo1.promptlens.editor.AttachmentKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class LensFlowTest {

    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    /** O rascunho é do processo e fica salvo: um teste não pode herdar o texto do anterior. */
    @Before
    fun emptyDraft() {
        rule.runOnIdle { (rule.activity.application as PromptLensApp).graph.editor.updateText("") }
        rule.waitForIdle()
    }

    private fun str(id: Int): String = rule.activity.getString(id)

    private fun tab(label: Int) = rule.onNode(hasText(str(label)) and hasClickAction())

    private fun draftField() = rule.onNode(hasSetTextAction())

    @Test
    fun navigatesAcrossAllFiveAreas() {
        tab(R.string.area_agentes).performClick()
        rule.onNode(hasText(str(R.string.agents_title))).assertIsDisplayed()

        tab(R.string.area_projetos).performClick()
        rule.onNode(hasText(str(R.string.project_create))).performScrollTo().assertIsDisplayed()

        tab(R.string.area_biblioteca).performClick()
        rule.onNode(hasText(str(R.string.library_prompts_title))).assertIsDisplayed()

        tab(R.string.area_configuracoes_short).performClick()
        rule.onNode(hasText(str(R.string.settings_accounts))).assertIsDisplayed()

        tab(R.string.area_inicio).performClick()
        draftField().assertIsDisplayed()
    }

    @Test
    fun draftSurvivesAreaSwitchAndReturn() {
        draftField().performTextInput("corrija a busca")

        tab(R.string.area_agentes).performClick()
        rule.onNode(hasText(str(R.string.agents_title))).assertIsDisplayed()
        tab(R.string.area_inicio).performClick()

        draftField().assertTextContains("corrija a busca")
    }

    @Test
    fun attachmentRemovalFlowClearsSourceAndDraftAttachments() {
        val editor = (rule.activity.application as PromptLensApp).graph.editor
        editor.addAttachment(
            Attachment(id = "anexo-teste", name = "notas-teste.txt", kind = AttachmentKind.File, text = "conteudo de teste"),
        )
        rule.waitForIdle()

        val level = editor.state.value.draft.level
        rule.onNode(hasText(rule.activity.getString(R.string.context_level_summary, level)) and hasClickAction())
            .performClick()
        // A lista do contexto é montada depois do toque (payload em segundo plano): o controle só é tocado
        // quando está composto e visível. Espera por condição, sem atraso fixo e sem repetir o toque.
        val remove = rule.onNode(hasContentDescription(rule.activity.getString(R.string.remove_source_cd, "notas-teste.txt")))
        rule.waitUntil(timeoutMillis = 5_000) { runCatching { remove.fetchSemanticsNode() }.isSuccess }
        // A íris de contexto fica acima da lista: em tela baixa é preciso rolar até a fonte.
        remove.performScrollTo()
        rule.waitUntil(timeoutMillis = 5_000) { remove.isDisplayedNow() }
        remove.performClick()

        rule.waitUntil(timeoutMillis = 5_000) { editor.state.value.draft.attachments.isEmpty() }
        rule.onAllNodes(hasText("notas-teste.txt")).assertCountEquals(0)
    }

    @Test
    fun rotationWhileRunningDoesNotRepeatImprovement() {
        selectSimulatedImprover()
        val before = simulatedRequests()
        draftField().performTextInput("pedido de rotação")
        // O texto chega à sessão de forma assíncrona; o botão só habilita depois disso.
        rule.waitUntil(timeoutMillis = 5_000) {
            (rule.activity.application as PromptLensApp).graph.editor.snapshot().text.contains("pedido de rotação")
        }
        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodes(hasText(str(R.string.action_improve)) and hasClickAction()).fetchSemanticsNodes().isNotEmpty()
        }
        rule.onNode(hasText(str(R.string.action_improve)) and hasClickAction()).performScrollTo().performClick()
        // Pedido vago: as perguntas da R7 aparecem antes e nada é enviado até a pessoa escolher.
        rule.onNode(hasText(str(R.string.clarify_skip)) and hasClickAction()).performScrollTo().performClick()
        // Espera o melhorador estar em andamento (a invocação é contada antes do atraso de 1,2 s).
        // Esperar o título "Melhorando" na UI falhava quando o estado Running passava rápido demais para ser composto.
        rule.waitUntil(timeoutMillis = 5_000) { simulatedRequests() > before }

        rule.activityRule.scenario.recreate()
        rule.waitForIdle()

        rule.waitUntil(timeoutMillis = 10_000) {
            rule.onAllNodes(hasText(str(R.string.result_title))).fetchSemanticsNodes().isNotEmpty()
        }
        assertEquals(1, simulatedRequests() - before)
    }

    @Test
    fun vagueRequestAsksFirstAndSendsTheAnswers() {
        selectSimulatedImprover()
        val editor = (rule.activity.application as PromptLensApp).graph.editor
        val before = simulatedRequests()
        draftField().performTextInput("adiciona um botão")
        rule.waitUntil(timeoutMillis = 5_000) { editor.snapshot().text.contains("adiciona um botão") }
        rule.onNode(hasText(str(R.string.action_improve)) and hasClickAction()).performScrollTo().performClick()

        rule.onNode(hasText(str(R.string.clarify_title))).performScrollTo().assertIsDisplayed()
        assertEquals(0, simulatedRequests() - before)
        // Cada campo tem o nome da própria pergunta no leitor de tela.
        val questions = clarifyQuestions(
            "adiciona um botão",
            false,
            rule.activity.resources.configuration.locales[0].toLanguageTag(),
        )
        assertEquals(3, questions.size)
        // Uma pergunta por vez: a seta leva à próxima e a de voltar, à primeira.
        questions.forEachIndexed { index, question ->
            rule.onNode(hasContentDescription(question.prompt) and hasSetTextAction()).assertExists()
            if (index < questions.lastIndex) rule.onNode(hasTestTag("clarify_next")).performScrollTo().performClick()
        }
        repeat(questions.lastIndex) { rule.onNode(hasTestTag("clarify_previous")).performScrollTo().performClick() }
        rule.onNode(hasContentDescription(questions.first().prompt) and hasSetTextAction())
            .performScrollTo().performTextInput("tela de relatórios")
        rule.onNode(hasText(str(R.string.clarify_submit)) and hasClickAction()).performScrollTo().performClick()

        rule.waitUntil(timeoutMillis = 10_000) {
            rule.onAllNodes(hasText(str(R.string.result_title))).fetchSemanticsNodes().isNotEmpty()
        }
        assertEquals(1, simulatedRequests() - before)
        assertTrue(editor.snapshot().text.contains("tela de relatórios"))
        rule.onNode(hasTestTag("fresh_reader_btn")).performScrollTo().assertIsDisplayed()
    }
}

/** Verdadeiro quando o nó existe e está visível na janela agora. Não lança, para servir de condição de espera. */
private fun SemanticsNodeInteraction.isDisplayedNow(): Boolean = try {
    assertIsDisplayed()
    true
} catch (notDisplayed: AssertionError) {
    false
}
