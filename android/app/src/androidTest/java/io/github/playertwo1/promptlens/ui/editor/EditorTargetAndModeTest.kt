package io.github.playertwo1.promptlens.ui.editor

import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.OptimizationTarget
import io.github.playertwo1.promptlens.core.builtInStructures
import io.github.playertwo1.promptlens.editor.EditorMode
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
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class EditorTargetAndModeTest {

    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private lateinit var testScope: CoroutineScope

    private fun str(id: Int): String = rule.activity.getString(id)

    private fun newSession(initialText: String = "Fix retry backoff"): EditorSession {
        val improver = object : PromptImprover {
            override val source: ResultSource = ResultSource.Synthetic
            override suspend fun improve(payload: PreparedPayload): ImprovedText = ImprovedText("improved", source)
        }
        return EditorSession(scope = testScope, improver = improver).apply {
            updateText(initialText)
        }
    }

    @Before
    fun setUp() {
        testScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    }

    @After
    fun tearDown() {
        testScope.cancel()
    }

    @Test
    fun homeEditorRendersTargetToggleAbovePromptFieldAndSwitchesTarget() {
        val session = newSession()

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                Column(modifier = Modifier.verticalScroll(rememberScrollState())) {
                    EditorPanel(session = session, compact = false)
                }
            }
        }

        val targetNode = rule.onNode(hasTestTag("optimization_target_toggle"))
        val fieldNode = rule.onNode(hasContentDescription(str(R.string.editor_field_description)))

        targetNode.assertIsDisplayed()
        fieldNode.assertIsDisplayed()

        val targetBounds = targetNode.getUnclippedBoundsInRoot()
        val fieldBounds = fieldNode.getUnclippedBoundsInRoot()
        assertTrue(
            "Expected target toggle (${targetBounds.bottom}) above prompt field (${fieldBounds.top})",
            targetBounds.bottom <= fieldBounds.top,
        )

        rule.onNode(hasText(str(R.string.target_system_prompt))).performClick()
        assertEquals(OptimizationTarget.SYSTEM_PROMPT, session.state.value.draft.target)

        rule.onNode(hasText(str(R.string.target_user_prompt))).performClick()
        assertEquals(OptimizationTarget.USER_PROMPT, session.state.value.draft.target)
    }

    @Test
    fun compactEditorShowsActiveModeAndSwitchesModeInlineWithoutOpeningModes() {
        val session = newSession()
        val firstStructure = builtInStructures().first()
        session.setStructure(firstStructure.id)
        var openedModes = 0

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                Column(modifier = Modifier.verticalScroll(rememberScrollState())) {
                    EditorPanel(
                        session = session,
                        compact = true,
                        onOpenModes = { openedModes++ },
                    )
                }
            }
        }

        val modeChip = rule.onNode(hasTestTag("compact_mode_chip"))
        modeChip.assertIsDisplayed()
        rule.onNode(hasText(formatCompactModeLabel(str(R.string.mode_auto_short), firstStructure.label)))
            .assertIsDisplayed()
        assertEquals(0, rule.onAllNodesWithTag("compact_mode_picker").fetchSemanticsNodes().size)

        modeChip.performClick()
        rule.onNode(hasTestTag("compact_mode_picker")).assertIsDisplayed()
        rule.onNode(hasTestTag("compact_mode_option_${EditorMode.BugFix.name}")).performClick()

        assertEquals(EditorMode.BugFix, session.state.value.draft.mode)
        assertEquals(0, openedModes)
        assertEquals(0, rule.onAllNodesWithTag("compact_mode_picker").fetchSemanticsNodes().size)

        modeChip.performClick()
        rule.onNode(hasTestTag("compact_mode_open_settings")).performClick()
        assertEquals(1, openedModes)
    }
}
