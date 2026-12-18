package io.github.playertwo1.promptlens.ui.agent

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.FakeAgent
import io.github.playertwo1.promptlens.agent.autonomy.ActionKind
import io.github.playertwo1.promptlens.agent.autonomy.ActionPresentation
import io.github.playertwo1.promptlens.agent.autonomy.AutonomyMode
import io.github.playertwo1.promptlens.agent.autonomy.EffectState
import io.github.playertwo1.promptlens.agent.autonomy.EffectView
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

private const val CONTAINER_TAG = "autonomy-test-container"

/**
 * Painel de autonomia com fonte 1,3x: o botão "Usar nesta sessão" fica dentro da altura do contêiner (fixo na
 * base), e o cartão de operação só oferece cancelar quando o executor sabe cancelar.
 */
@RunWith(AndroidJUnit4::class)
class AutonomyCardsTest {
    @get:Rule
    val rule = createComposeRule()

    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    private fun str(id: Int): String = context.getString(id)

    private fun session(): ChatSession = ChatSession(
        id = "sessao-teste",
        title = "Conversa",
        account = AccountRef("simulado", FakeAgent.ACCOUNT_ID),
        accountName = "Simulado",
        modelId = FakeAgent.MODELS.first().id,
        modelName = FakeAgent.MODELS.first().name,
        messages = emptyList(),
        revision = 0L,
        activeRequestId = null,
        updatedAt = 0L,
        autonomy = AutonomyMode.Supervised,
        projectId = "atlas",
        projectName = "Atlas",
    )

    private fun setPanelIn(heightDp: Int, compact: Boolean, scrollMaxHeight: androidx.compose.ui.unit.Dp?) {
        rule.setContent {
            val base = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(base.density, fontScale = 1.3f)) {
                PromptLensTheme(mode = ThemeMode.Dark) {
                    Column(Modifier.width(360.dp).height(heightDp.dp).testTag(CONTAINER_TAG)) {
                        AutonomyPanel(
                            session = session(),
                            onUseInSession = {},
                            onUseAsDefault = { false },
                            modifier = Modifier.weight(1f),
                            compact = compact,
                            scrollMaxHeight = scrollMaxHeight,
                        )
                    }
                }
            }
        }
    }

    private fun assertButtonInsideContainer() {
        rule.onNodeWithTag(TAG_USE_SESSION).assertIsDisplayed()
        val container = rule.onNodeWithTag(CONTAINER_TAG).fetchSemanticsNode().boundsInRoot
        val button = rule.onNodeWithTag(TAG_USE_SESSION).fetchSemanticsNode().boundsInRoot
        assertTrue("botão abaixo da base do painel: fundo ${button.bottom} > ${container.bottom}", button.bottom <= container.bottom)
    }

    @Test
    fun useInSessionStaysAtTheBottomOfTheFullScreenPanelWithLargeFont() {
        setPanelIn(heightDp = 520, compact = false, scrollMaxHeight = null)
        assertButtonInsideContainer()
    }

    @Test
    fun useInSessionStaysAtTheBottomOfTheBubblePanelWithLargeFont() {
        setPanelIn(heightDp = 520, compact = true, scrollMaxHeight = 160.dp)
        assertButtonInsideContainer()
    }

    private fun operation(state: EffectState, cancellable: Boolean) = EffectView(
        id = "efeito-1",
        kind = ActionKind.Push,
        state = state,
        blockReason = null,
        fingerprint = "fp",
        argumentsHash = "hash",
        presentation = ActionPresentation("Publicar", "origin/main", "git push", "Envia os commits"),
        policyVersion = 1L,
        cancellable = cancellable,
    )

    @Test
    fun runningOperationOffersCancelOnlyWhenTheExecutorCanCancel() {
        var cancelled = 0
        rule.setContent {
            PromptLensTheme(mode = ThemeMode.Dark) {
                Column {
                    OperationCard(view = operation(EffectState.Running, cancellable = true), onCancel = { cancelled++ })
                }
            }
        }
        rule.onNodeWithTag(TAG_OPERATION_CARD).assertIsDisplayed()
        rule.onNode(hasText(str(R.string.operation_state_running))).assertIsDisplayed()
        rule.onNodeWithTag(TAG_CANCEL_OPERATION).performClick()
        assertEquals(1, cancelled)
    }

    @Test
    fun runningOperationWithoutCancelSupportHasNoCancelButton() {
        rule.setContent {
            PromptLensTheme(mode = ThemeMode.Dark) {
                Column {
                    OperationCard(view = operation(EffectState.Running, cancellable = false), onCancel = {})
                }
            }
        }
        rule.onNodeWithTag(TAG_OPERATION_CARD).assertIsDisplayed()
        assertEquals(0, rule.onAllNodesWithTag(TAG_CANCEL_OPERATION).fetchSemanticsNodes().size)
    }

    @Test
    fun uncertainOperationSaysNothingWillBeRepeatedAndOffersNoCancel() {
        rule.setContent {
            PromptLensTheme(mode = ThemeMode.Dark) {
                Column {
                    OperationCard(view = operation(EffectState.Uncertain, cancellable = false), onCancel = {})
                }
            }
        }
        rule.onNode(hasText(str(R.string.operation_uncertain_note))).assertIsDisplayed()
        rule.onNode(hasText(str(R.string.operation_state_uncertain))).assertIsDisplayed()
        assertEquals(0, rule.onAllNodesWithTag(TAG_CANCEL_OPERATION).fetchSemanticsNodes().size)
    }
}
