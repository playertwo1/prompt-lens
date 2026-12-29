package io.github.playertwo1.promptlens.ui.swarm

import android.content.res.Configuration
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.MAX_QUICK_TEXT_CHARS
import io.github.playertwo1.promptlens.core.SwarmPromptDraft
import io.github.playertwo1.promptlens.core.SwarmTemplateId
import io.github.playertwo1.promptlens.core.renderSwarmPrompt
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.util.Locale

@RunWith(AndroidJUnit4::class)
class SwarmPromptScreensTest {

    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private fun str(id: Int, vararg args: Any): String = rule.activity.getString(id, *args)

    private val isSelectableGroup = SemanticsMatcher.keyIsDefined(SemanticsProperties.SelectableGroup)

    @Test
    fun secondaryButtonsStackVerticallyAt360dpAndLargeFontScale() {
        val baseConfig = rule.activity.resources.configuration
        val largeConfig = Configuration(baseConfig).apply { fontScale = 1.3f }
        rule.setContent {
            CompositionLocalProvider(
                LocalConfiguration provides largeConfig,
                LocalDensity provides Density(density = LocalDensity.current.density, fontScale = 1.3f),
            ) {
                PromptLensTheme(mode = ThemeMode.System) {
                    Box(modifier = Modifier.width(360.dp).fillMaxSize()) {
                        SwarmPromptBuilderContent(
                            draft = SwarmPromptDraft(template = SwarmTemplateId.SwarmParallelImpl, goal = "Build UI"),
                            leftOut = emptyList(),
                            saveStatus = SwarmPromptSaveStatus.Idle,
                            onEdit = {},
                            onCopyPrompt = {},
                            onOpenInEditor = {},
                            onSaveQuickPrompt = { _, _ -> },
                            onBack = {},
                        )
                    }
                }
            }
        }

        val editorBounds = rule.onNodeWithTag("swarm_open_editor").performScrollTo().getUnclippedBoundsInRoot()
        val saveBounds = rule.onNodeWithTag("swarm_save_prompt").performScrollTo().getUnclippedBoundsInRoot()
        assertTrue(
            "Expected save button below editor button, got editor=$editorBounds save=$saveBounds",
            saveBounds.top >= editorBounds.bottom,
        )
        assertEquals(
            (editorBounds.right - editorBounds.left).value,
            (saveBounds.right - saveBounds.left).value,
            2f,
        )
    }

    @Test
    fun previewDisplaysLiveCharacterCounterAndUpdatesWithGoal() {
        var draft by mutableStateOf(
            SwarmPromptDraft(template = SwarmTemplateId.SwarmParallelImpl, goal = "Initial"),
        )
        val config = Configuration(rule.activity.resources.configuration).apply { setLocale(Locale.ENGLISH) }
        rule.setContent {
            CompositionLocalProvider(LocalConfiguration provides config) {
                PromptLensTheme(mode = ThemeMode.System) {
                    SwarmPromptBuilderContent(
                        draft = draft,
                        leftOut = emptyList(),
                        saveStatus = SwarmPromptSaveStatus.Idle,
                        onEdit = { change -> draft = change(draft) },
                        onCopyPrompt = {},
                        onOpenInEditor = {},
                        onSaveQuickPrompt = { _, _ -> },
                        onBack = {},
                    )
                }
            }
        }

        val expected = renderSwarmPrompt(draft, "en")
        rule.onNodeWithTag("swarm_prompt_counter")
            .performScrollTo()
            .assertIsDisplayed()
            .assertTextContains(str(R.string.prompt_counter, expected.length, MAX_QUICK_TEXT_CHARS))

        rule.runOnIdle { draft = draft.copy(goal = "Initial goal extended") }
        val updated = renderSwarmPrompt(draft, "en")
        rule.onNodeWithTag("swarm_prompt_counter")
            .performScrollTo()
            .assertTextContains(str(R.string.prompt_counter, updated.length, MAX_QUICK_TEXT_CHARS))
    }

    @Test
    fun talkBackHeadingsAndSelectableGroupsArePresent() {
        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                SwarmTemplateSelectorContent(
                    selected = SwarmTemplateId.SwarmParallelImpl,
                    projectName = null,
                    contextCount = 0,
                    onSelect = {},
                    onContinue = {},
                    onBack = {},
                )
            }
        }

        rule.onNode(isHeading() and SemanticsMatcher.expectValue(SemanticsProperties.Text, listOf(androidx.compose.ui.text.AnnotatedString(str(R.string.swarm_tpl_group_swarm)))))
            .assertExists()
        rule.onNode(hasTestTag("swarm_mode_swarm_parallel_impl") and hasAnyAncestor(isSelectableGroup))
            .assertExists()
        rule.onNode(hasTestTag("swarm_mode_teamwork") and hasAnyAncestor(isSelectableGroup))
            .assertExists()
    }

    @Test
    fun builderRadioGroupsExposeSelectableGroupSemantics() {
        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                SwarmPromptBuilderContent(
                    draft = SwarmPromptDraft(template = SwarmTemplateId.Teamwork),
                    leftOut = emptyList(),
                    saveStatus = SwarmPromptSaveStatus.Idle,
                    onEdit = {},
                    onCopyPrompt = {},
                    onOpenInEditor = {},
                    onSaveQuickPrompt = { _, _ -> },
                    onBack = {},
                )
            }
        }

        rule.onNode(hasTestTag("swarm_target_antigravity") and hasAnyAncestor(isSelectableGroup))
            .assertExists()
        rule.onNode(hasTestTag("swarm_teamwork_path_distributedcoding") and hasAnyAncestor(isSelectableGroup))
            .assertExists()
    }

    @Test
    fun singleLineFieldsSanitizeNewlinesAndKeepSubagentLowercase() {
        var draft by mutableStateOf(
            SwarmPromptDraft(template = SwarmTemplateId.Subagents, subagentTarget = ""),
        )
        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                SwarmPromptBuilderContent(
                    draft = draft,
                    leftOut = emptyList(),
                    saveStatus = SwarmPromptSaveStatus.Idle,
                    onEdit = { change -> draft = change(draft) },
                    onCopyPrompt = {},
                    onOpenInEditor = {},
                    onSaveQuickPrompt = { _, _ -> },
                    onBack = {},
                )
            }
        }

        rule.onNodeWithTag("swarm_subagent_target")
            .performScrollTo()
            .performTextInput("research\nbrowser")
        rule.runOnIdle {
            assertFalse("Expected no newlines in subagentTarget", '\n' in draft.subagentTarget)
            assertEquals("research browser", draft.subagentTarget)
        }
    }

    @Test
    fun localeChangeRecomposesPromptPreviewImmediately() {
        var activeLocale by mutableStateOf(Locale.forLanguageTag("pt-BR"))
        val baseConfig = rule.activity.resources.configuration
        rule.setContent {
            val config = Configuration(baseConfig).apply { setLocale(activeLocale) }
            CompositionLocalProvider(LocalConfiguration provides config) {
                PromptLensTheme(mode = ThemeMode.System) {
                    SwarmPromptBuilderContent(
                        draft = SwarmPromptDraft(template = SwarmTemplateId.SwarmParallelImpl, goal = "Sync"),
                        leftOut = emptyList(),
                        saveStatus = SwarmPromptSaveStatus.Idle,
                        onEdit = {},
                        onCopyPrompt = {},
                        onOpenInEditor = {},
                        onSaveQuickPrompt = { _, _ -> },
                        onBack = {},
                    )
                }
            }
        }

        rule.onNodeWithText("Workers e donos", substring = true).performScrollTo().assertExists()
        rule.runOnIdle { activeLocale = Locale.ENGLISH }
        rule.onNodeWithText("Workers and ownership", substring = true).performScrollTo().assertExists()
    }
}
