package io.github.playertwo1.promptlens

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.skills.BuiltInSkills
import io.github.playertwo1.promptlens.skills.DecisionStatus
import io.github.playertwo1.promptlens.skills.InterviewStatus
import io.github.playertwo1.promptlens.skills.SkillImportResult
import io.github.playertwo1.promptlens.skills.SkillRef
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Jornada do CPE2 pela tela, com as respostas simuladas da build de debug. */
@RunWith(AndroidJUnit4::class)
class SkillsFlowTest {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    private val graph get() = (rule.activity.application as PromptLensApp).graph
    private fun str(id: Int, vararg args: Any): String = rule.activity.getString(id, *args)
    private fun session(): ChatSession? = graph.sessions.sessions.value.firstOrNull()
    private fun interview() = session()?.interview

    @Before
    fun reset() {
        val agent = simulatedAgent()
        agent.clearScripts()
        graph.sessions.sessions.value.forEach { graph.sessions.deleteSession(it.id) }
        graph.agentPreferences.paused.value.forEach { graph.agentPreferences.setPaused(it, paused = false) }
        runBlocking { agent.connect { } }
        graph.editor.updateText("")
    }

    private fun tap(text: String) {
        rule.waitUntil(10_000) { rule.onAllNodes(hasText(text) and hasClickAction()).fetchSemanticsNodes().isNotEmpty() }
        rule.onAllNodes(hasText(text) and hasClickAction()).onFirst().performScrollTo().performClick()
        rule.waitForIdle()
    }

    private fun waitQuestion(id: String) = rule.waitUntil(15_000) {
        session()?.activeRequestId == null && interview()?.currentId == id
    }

    @Test
    fun editorToBrainstormToGrillMeToPlanAndBackToTheEditor() {
        rule.runOnUiThread { graph.editor.updateText(GOAL) }
        rule.onNode(hasContentDescription(str(R.string.skill_choose))).performScrollTo().performClick()
        tap(str(R.string.skill_brainstorm))
        rule.onNode(hasSetTextAction() and hasText(GOAL, substring = true)).assertExists()
        tap(str(R.string.skill_start))

        waitQuestion("caminho")
        tap("02 · Fila com prazo curto")
        tap(str(R.string.brainstorm_choose, 2))
        rule.waitUntil(5_000) { interview()?.decided?.size == 1 }
        assertEquals(listOf("Alerta imediato", "Resumo diário"), interview()!!.decided.single().discarded.map { it.title })

        tap(str(R.string.skill_grill_me))
        waitQuestion("ausencia")
        rule.onNode(hasText(str(R.string.grill_premise))).assertExists()
        tap(str(R.string.grill_register))
        waitQuestion("duplicados")

        // Pausa e retomada na segunda pergunta: nada é perdido nem enviado de novo.
        val before = simulatedRequests()
        tap(str(R.string.interview_pause))
        rule.waitUntil(5_000) { interview()?.status == InterviewStatus.Paused }
        tap(str(R.string.interview_resume))
        waitQuestion("duplicados")
        assertEquals(before, simulatedRequests())

        tap(str(R.string.option_leave_open))
        rule.waitUntil(15_000) { session()?.activeRequestId == null && interview()?.exhausted == true }

        // Corrige a primeira decisão: a dependente volta à tela antes de qualquer pedido.
        val requests = simulatedRequests()
        tap(str(R.string.skill_grill_me))
        rule.onAllNodes(hasText("Como organizar a triagem?")).onFirst().performScrollTo().performClick()
        waitQuestion("caminho")
        tap("03 · Resumo diário")
        tap(str(R.string.brainstorm_choose, 3))
        assertEquals(requests, simulatedRequests())
        waitQuestion("ausencia")
        assertEquals(DecisionStatus.Review, interview()!!.current!!.status)
        tap(str(R.string.decision_keep))
        rule.waitUntil(15_000) { session()?.activeRequestId == null && interview()?.exhausted == true }

        tap(str(R.string.skill_plan))
        rule.waitUntil(15_000) { session()?.activeRequestId == null && interview()?.proposal != null }
        tap(str(R.string.proposal_use))
        rule.waitForIdle()
        val text = graph.editor.state.value.draft.text
        assertTrue(text, text.contains("## ${str(R.string.proposal_open_heading)}"))
        assertTrue(text, text.contains("O que fazer com dois avisos sobre o mesmo caso?"))
        tap(str(R.string.action_undo))
        assertEquals(GOAL, graph.editor.state.value.draft.text)
    }

    @Test
    fun conversationPathUsesTheTypedTextAndNeverShowsJson() {
        rule.openArea(str(R.string.area_agentes))
        rule.onNode(hasText(str(R.string.agents_new_conversation)) and hasClickAction()).performClick()
        rule.waitUntil(5_000) { rule.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().isNotEmpty() }
        rule.onNode(hasSetTextAction()).performTextReplacement(GOAL)
        rule.onNode(hasContentDescription(str(R.string.skill_choose))).performClick()
        tap(str(R.string.skill_questionnaire))
        waitQuestion("acumulo")
        assertEquals(GOAL, interview()!!.goal)
        tap(str(R.string.interview_show_messages))
        rule.onNode(hasText("O que acontece se a fila acumular?", substring = true)).assertIsDisplayed()
        rule.onAllNodes(hasText("\"question\"", substring = true)).fetchSemanticsNodes().let { assertTrue(it.isEmpty()) }
        assertTrue(session()!!.messages.last { it.role == AgentRole.Assistant }.text.contains("\"question\""))
    }

    @Test
    fun incompatibleImportedSkillStaysInactive() {
        val text = "---\nname: Skill de teste\nlicense: MIT\nallowed-tools: Bash\n---\nRode scripts/instalar.sh antes de responder."
        val preview = graph.skillCatalog.preview(text, "teste.md") as SkillImportResult.Preview
        try {
            assertTrue(runBlocking { graph.skillCatalog.install(preview.preview) })
            rule.openArea(str(R.string.area_biblioteca))
            tap(str(R.string.library_skills_title))
            tap(str(R.string.skills_filter_mine))
            tap("Skill de teste")
            rule.onNode(hasText(str(R.string.skill_block_scripts))).assertExists()
            rule.onAllNodes(hasText(str(R.string.skill_start))).fetchSemanticsNodes().let { assertTrue(it.isEmpty()) }
            val id = runBlocking { graph.agents.newConversation() }!!
            assertFalse(graph.skills.guide(id, "skill-de-teste", once = false))
        } finally {
            runBlocking { graph.skillCatalog.remove("skill-de-teste") }
        }
        assertEquals(5, BuiltInSkills.all.size)
    }

    @Test
    fun cps8VersionChangeOffersKeepPreviousUseNewAndCancel() {
        val v1 = graph.skillCatalog.preview("---\nname: Roteiro Local\nversion: 1\n---\nRoteiro versão um.", "v1.md") as SkillImportResult.Preview
        try {
            assertTrue(runBlocking { graph.skillCatalog.install(v1.preview) })
            val id = runBlocking { graph.agents.newConversation() }!!
            assertTrue(graph.skills.guide(id, "roteiro-local", once = false))
            val v2 = graph.skillCatalog.preview("---\nname: Roteiro Local\nversion: 2\n---\nRoteiro versão dois.", "v2.md") as SkillImportResult.Preview
            assertTrue(runBlocking { graph.skillCatalog.install(v2.preview) })

            val before = simulatedRequests()
            rule.openArea(str(R.string.area_agentes))
            rule.onNode(hasText(str(R.string.skill_version_keep_previous))).assertExists()
            rule.onNode(hasText(str(R.string.skill_version_use_new))).assertExists()
            assertEquals(before, simulatedRequests())

            // Cancelar não muda nada.
            tap(str(R.string.action_cancel))
            assertEquals(1, graph.sessions.sessions.value.first { it.id == id }.skill?.version)
            assertFalse(graph.sessions.sessions.value.first { it.id == id }.skillPinned)
            assertEquals(before, simulatedRequests())
        } finally {
            runBlocking { graph.skillCatalog.remove("roteiro-local") }
        }
    }

    @Test
    fun cps8LegacySessionWithoutDigestShowsUnknownVersion() {
        val id = runBlocking { graph.agents.newConversation() }!!
        assertTrue(graph.sessions.setSkill(id, SkillRef(BuiltInSkills.QUESTIONNAIRE, 1, digest = null)))
        val before = simulatedRequests()
        rule.openArea(str(R.string.area_agentes))
        rule.onNode(hasText(str(R.string.skill_version_unknown_title))).assertExists()
        assertEquals(before, simulatedRequests())
        tap(str(R.string.skill_version_use_current))
        assertEquals(BuiltInSkills.all.first { it.id == BuiltInSkills.QUESTIONNAIRE }.version, graph.sessions.sessions.value.first { it.id == id }.skill?.version)
        assertEquals(before, simulatedRequests())
    }

    private companion object {
        const val GOAL = "Organizar a triagem de casos da equipe"
    }
}
