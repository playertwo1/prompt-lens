package io.github.playertwo1.promptlens.ui.editor

import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.ImprovedText
import io.github.playertwo1.promptlens.editor.PreparedPayload
import io.github.playertwo1.promptlens.editor.PromptImprover
import io.github.playertwo1.promptlens.editor.ResultSource
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ScopeFlowTest {

    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private lateinit var testScope: CoroutineScope
    private var improverCalls = 0

    private fun str(id: Int): String = rule.activity.getString(id)

    private fun newSession(initialText: String): EditorSession {
        val improver = object : PromptImprover {
            override val source: ResultSource = ResultSource.Synthetic
            override suspend fun improve(payload: PreparedPayload): ImprovedText {
                improverCalls++
                return ImprovedText("melhorado", source)
            }
        }
        return EditorSession(scope = testScope, improver = improver).apply {
            updateText(initialText)
        }
    }

    @Before
    fun setUp() {
        improverCalls = 0
        testScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    }

    @After
    fun tearDown() {
        testScope.cancel()
    }

    @Test
    fun scopePreviewShowsFourModesPartsAndDiffAndCancelKeepsOriginal() {
        val original = "troque a cor sem alterar o layout. Se possível, adicione comentário"
        val session = newSession(original)

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                Column(modifier = Modifier.verticalScroll(rememberScrollState())) {
                    EditorPanel(session = session, compact = false)
                }
            }
        }

        rule.onNode(hasTestTag("scope_open_btn") and hasClickAction()).performScrollTo().performClick()
        rule.onNode(hasTestTag("scope_panel")).assertIsDisplayed()

        rule.onNode(hasText(str(R.string.scope_mode_essential))).assertIsDisplayed()
        rule.onNode(hasText(str(R.string.scope_mode_balanced))).assertIsDisplayed()
        rule.onNode(hasText(str(R.string.scope_mode_expanded))).assertIsDisplayed()
        rule.onNode(hasText(str(R.string.scope_mode_free))).assertIsDisplayed()
        rule.onNode(hasTestTag("scope_requirements")).assertIsDisplayed()
        rule.onNode(hasTestTag("scope_exclusions")).assertIsDisplayed()
        rule.onNode(hasTestTag("scope_suggestions")).assertIsDisplayed()
        rule.onNode(hasTestTag("scope_diff")).assertIsDisplayed()

        rule.onNode(hasTestTag("scope_cancel")).performScrollTo().performClick()
        assertEquals(0, rule.onAllNodesWithTag("scope_panel").fetchSemanticsNodes().size)
        assertEquals(original, session.state.value.draft.text)
        assertEquals(0, improverCalls)
    }

    @Test
    fun scopeApplyUndoAndOriginalKeepZeroImproverCalls() {
        val original = "troque a cor sem alterar o layout"
        val session = newSession(original)

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                Column(modifier = Modifier.verticalScroll(rememberScrollState())) {
                    EditorPanel(session = session, compact = false)
                }
            }
        }

        rule.onNode(hasTestTag("scope_open_btn") and hasClickAction()).performScrollTo().performClick()
        rule.onNode(hasText(str(R.string.scope_mode_balanced))).performScrollTo().performClick()
        rule.onNode(hasTestTag("scope_apply")).performScrollTo().performClick()

        val applied = session.state.value.draft.text
        assertEquals(true, applied.contains("Escopo: Equilibrado") || applied.contains("Scope: Balanced"))
        assertEquals(0, improverCalls)

        rule.onNode(hasText(str(R.string.action_undo)) and hasClickAction()).performScrollTo().performClick()
        assertEquals(original, session.state.value.draft.text)

        rule.onNode(hasTestTag("scope_open_btn") and hasClickAction()).performScrollTo().performClick()
        rule.onNode(hasTestTag("scope_apply")).performScrollTo().performClick()
        rule.onNode(hasTestTag("scope_open_btn") and hasClickAction()).performScrollTo().performClick()
        rule.onNode(hasTestTag("scope_original")).performScrollTo().performClick()
        assertEquals(original, session.state.value.draft.text)
        assertEquals(0, improverCalls)
    }
}
