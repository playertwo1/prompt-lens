package io.github.playertwo1.promptlens

import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.playertwo1.promptlens.agent.FunctionChoice
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Tela Contas e modelos: tocar no modelo mostra a marcação na hora (a escolha é observada, não lida uma vez).
 * As seções de conta e modelo ficam abaixo da dobra; o toque só vale depois de rolar até o item.
 */
@RunWith(AndroidJUnit4::class)
class ContasSelecaoTest {

    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    private val graph get() = (rule.activity.application as PromptLensApp).graph

    private fun str(id: Int, vararg args: Any): String = rule.activity.getString(id, *args)

    @Before
    fun resetChoice() {
        runBlocking { simulatedAgent().connect { } }
        graph.agents.setConversationChoice(FunctionChoice(null, null))
    }

    /** P1.10: com uma conta conectada, "Adicionar conta" continua visível (não some quando já há conta). */
    @Test
    fun connectedAccountStillOffersAddAccount() {
        rule.openArea(str(R.string.area_configuracoes_short), str(R.string.area_configuracoes))
        rule.onNode(hasText(str(R.string.settings_accounts)) and hasClickAction()).performClick()

        rule.onNode(hasText(str(R.string.contas_add_account)) and hasClickAction()).performScrollTo().assertIsDisplayed()
    }

    @Test
    fun tappingAModelShowsItSelectedRightAway() {
        rule.openArea(str(R.string.area_configuracoes_short), str(R.string.area_configuracoes))
        rule.onNode(hasText(str(R.string.settings_accounts)) and hasClickAction()).performClick()

        rule.onNode(hasText("Simulado") and hasClickAction()).performScrollTo().performClick()
        val firstModel = "Simulado rápido"
        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodes(hasText(firstModel) and hasClickAction()).fetchSemanticsNodes().isNotEmpty()
        }
        rule.onNode(hasText(firstModel) and hasClickAction()).performScrollTo()
            .assert(hasContentDescription(str(R.string.contas_selected)).not())

        rule.onNode(hasText(firstModel) and hasClickAction()).performClick()

        rule.onNode(hasText(firstModel) and hasClickAction()).performScrollTo()
            .assert(hasContentDescription(str(R.string.contas_selected)))
        assertEquals("simulado-rapido", graph.agents.conversationChoice().modelId)

        // Tapping the already selected account keeps the saved model selected.
        rule.onNode(hasText("Simulado") and hasClickAction()).performScrollTo().performClick()
        assertEquals("simulado-rapido", graph.agents.conversationChoice().modelId)
    }

    @Test
    fun modeSwitcherUpdatesChoiceSectionIndependently() {
        graph.agents.setImproveChoice(FunctionChoice(null, null))
        rule.openArea(str(R.string.area_configuracoes_short), str(R.string.area_configuracoes))
        rule.onNode(hasText(str(R.string.settings_accounts)) and hasClickAction()).performClick()

        rule.onNode(hasText(str(R.string.contas_segment_improve)) and hasClickAction()).performScrollTo().performClick()
        rule.onNode(
            hasText(str(R.string.contas_choose_account, str(R.string.contas_function_improve))),
        ).performScrollTo().assertIsDisplayed()

        rule.onNode(hasText(str(R.string.contas_segment_agent)) and hasClickAction()).performScrollTo().performClick()
        rule.onNode(
            hasText(str(R.string.contas_choose_account, str(R.string.contas_function_agent))),
        ).performScrollTo().assertIsDisplayed()
    }

    /** O toque grava na função aberta, sem mexer na escolha das outras. */
    @Test
    fun choosingAnAccountSavesOnlyInTheOpenFunction() {
        val none = FunctionChoice(null, null)
        graph.agents.setImproveChoice(none)
        graph.agents.setSwarmChoice(none)
        rule.openArea(str(R.string.area_configuracoes_short), str(R.string.area_configuracoes))
        rule.onNode(hasText(str(R.string.settings_accounts)) and hasClickAction()).performClick()

        rule.onNode(hasText(str(R.string.shortcut_swarm)) and hasClickAction()).performScrollTo().performClick()
        rule.onNode(hasText("Simulado") and hasClickAction()).performScrollTo().performClick()
        rule.waitForIdle()
        assertEquals("simulado", graph.agents.swarmChoice().account?.providerId)
        assertEquals(none, graph.agents.conversationChoice())

        rule.onNode(hasText(str(R.string.contas_segment_improve)) and hasClickAction()).performScrollTo().performClick()
        rule.onNode(hasText("Simulado") and hasClickAction()).performScrollTo().performClick()
        rule.waitForIdle()
        assertEquals("simulado", graph.agents.improveChoice().account?.providerId)
        assertEquals(none, graph.agents.conversationChoice())
    }
}
