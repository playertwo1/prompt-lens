package io.github.playertwo1.promptlens

import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.lifecycle.Lifecycle
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.playertwo1.promptlens.agent.FakeAgent
import io.github.playertwo1.promptlens.agent.workServiceRunning
import io.github.playertwo1.promptlens.editor.ImproveState
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Gerações demoradas continuam com o app em segundo plano, a tela recriada ou fechada, e podem ser canceladas. */
@RunWith(AndroidJUnit4::class)
class BackgroundWorkFlowTest {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    private val graph get() = (rule.activity.application as PromptLensApp).graph
    private fun str(id: Int): String = rule.activity.getString(id)

    @Before
    fun reset() {
        simulatedAgent().clearScripts()
        resetSimulatedAgentState()
        selectSimulatedImprover()
        stopAll()
        rule.runOnUiThread { graph.editor.updateText("") }
    }

    @After
    fun stopAll() {
        simulatedAgent().clearScripts()
        graph.editor.cancel()
        graph.skillGeneration.cancel()
        graph.swarmGeneration.cancel()
    }

    private fun waitFor(condition: () -> Boolean) = rule.waitUntil(WAIT, condition)

    private fun exists(tag: String) = rule.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isNotEmpty()

    private fun waitText(text: String) = waitFor { rule.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes().isNotEmpty() }

    private fun tap(text: String) {
        waitFor { rule.onAllNodes(hasText(text) and hasClickAction()).fetchSemanticsNodes().isNotEmpty() }
        rule.onAllNodes(hasText(text) and hasClickAction()).onFirst().performScrollTo().performClick()
    }

    private fun tapTag(tag: String) {
        waitFor { exists(tag) }
        rule.onNodeWithTag(tag).performScrollTo().performClick()
    }

    private fun back() {
        rule.onNode(hasContentDescription(str(R.string.action_back))).performClick()
        rule.waitForIdle()
    }

    private fun enqueue(text: String) = simulatedAgent().enqueue(FakeAgent.Script.delayed(DELAY, text))

    @Test
    fun improveKeepsTheServiceWhileRunningInBackgroundAndStopsAfter() {
        enqueue("Melhorado em segundo plano")
        rule.runOnUiThread {
            graph.editor.updateText("um pedido demorado")
            graph.editor.improve()
        }
        waitFor { workServiceRunning() }
        rule.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        assertTrue(workServiceRunning())
        rule.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        waitFor { graph.editor.state.value.operation is ImproveState.Done }
        waitFor { !workServiceRunning() }
    }

    private fun openSkillGenerator() {
        rule.openArea(str(R.string.area_biblioteca))
        tap(str(R.string.library_skills_title))
        tap(str(R.string.skills_filter_generate))
    }

    private fun startSkill() {
        rule.runOnUiThread { graph.editor.updateText("Revisar o formulário") }
        openSkillGenerator()
        tap(str(R.string.skills_dynamic_generate_ai))
        waitFor { graph.skillGeneration.state.value.busy }
    }

    @Test
    fun skillsGenerationSurvivesRecreate() {
        enqueue("Skill gerada depois de recriar")
        startSkill()
        rule.activityRule.scenario.recreate()
        assertTrue(graph.skillGeneration.state.value.busy)
        waitFor { workServiceRunning() }
        waitText("Skill gerada depois de recriar")
        waitFor { !workServiceRunning() }
    }

    @Test
    fun skillsGenerationSurvivesLeavingAndReturning() {
        enqueue("Skill entregue ao voltar")
        startSkill()
        back()
        // Termina com a tela fechada; o resultado espera a volta.
        waitFor { graph.skillGeneration.state.value.result != null }
        tap(str(R.string.library_skills_title))
        waitText("Skill entregue ao voltar")
    }

    @Test
    fun skillsGenerationCanBeCancelled() {
        enqueue("Não deve aparecer")
        startSkill()
        tapTag("skill_generate_cancel")
        waitFor { !graph.skillGeneration.state.value.busy }
        waitFor { !workServiceRunning() }
        assertTrue(!exists("skill_generate_cancel"))
    }

    private fun startSwarm() {
        rule.openArea(str(R.string.area_agentes))
        waitText(str(R.string.agents_create_swarm_prompt))
        // A barra de ações é fixa: não há área rolável até o botão.
        rule.onNode(hasText(str(R.string.agents_create_swarm_prompt)) and hasClickAction()).performClick()
        tapTag("swarm_mode_swarm_parallel_impl")
        tapTag("swarm_define")
        waitFor { exists("swarm_goal") }
        rule.onNode(hasTestTag("swarm_goal") and hasSetTextAction()).performScrollTo().performTextReplacement("Plano de busca")
        tapTag("swarm_enhance_ai")
        waitFor { graph.swarmGeneration.state.value.busy }
    }

    private fun swarmReply(prompt: String) = "MODELOS: swarm_parallel_impl\nMOTIVO: partes independentes\nAVISOS: nenhum\nPROMPT:\n$prompt"

    @Test
    fun swarmGenerationSurvivesRecreate() {
        enqueue(swarmReply("/swarm depois de recriar"))
        startSwarm()
        rule.activityRule.scenario.recreate()
        assertTrue(graph.swarmGeneration.state.value.busy)
        waitText("/swarm depois de recriar")
        waitFor { !workServiceRunning() }
    }

    @Test
    fun swarmGenerationSurvivesLeavingAndReturning() {
        enqueue(swarmReply("/swarm entregue ao voltar"))
        startSwarm()
        back()
        waitFor { graph.swarmGeneration.state.value.result != null }
        tapTag("swarm_define")
        waitText("/swarm entregue ao voltar")
    }

    @Test
    fun swarmGenerationCanBeCancelled() {
        enqueue(swarmReply("/swarm não deve aparecer"))
        startSwarm()
        tapTag("swarm_enhance_cancel")
        waitFor { !graph.swarmGeneration.state.value.busy }
        waitFor { !workServiceRunning() }
        assertTrue(!exists("swarm_enhance_cancel"))
    }

    private companion object {
        const val DELAY = 6_000L
        const val WAIT = 20_000L
    }
}
