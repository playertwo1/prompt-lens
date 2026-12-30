package io.github.playertwo1.promptlens.ui.library

import android.content.res.Configuration
import androidx.activity.ComponentActivity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.unit.Density
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.MAX_QUICK_TITLE_CHARS
import io.github.playertwo1.promptlens.core.QuickLibrary
import io.github.playertwo1.promptlens.core.QuickPrompt
import io.github.playertwo1.promptlens.core.Rule
import io.github.playertwo1.promptlens.library.LibraryFile
import io.github.playertwo1.promptlens.library.LibraryRepository
import io.github.playertwo1.promptlens.library.LibraryState
import io.github.playertwo1.promptlens.library.LibraryStatus
import io.github.playertwo1.promptlens.library.LibraryStore
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

@RunWith(AndroidJUnit4::class)
class LibraryEditorScreenTest {

    @get:org.junit.Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private lateinit var testScope: CoroutineScope

    private fun str(id: Int): String = rule.activity.getString(id)
    private fun str(id: Int, vararg args: Any): String = rule.activity.getString(id, *args)

    @Before
    fun setUp() {
        testScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    }

    @After
    fun tearDown() {
        testScope.cancel()
    }

    private class GatedMemoryFile(
        initialBytes: ByteArray?,
        private val readGate: CountDownLatch? = null,
    ) : LibraryFile {
        @Volatile
        var bytes: ByteArray? = initialBytes

        override fun read(): ByteArray? {
            readGate?.await(5, TimeUnit.SECONDS)
            return bytes
        }

        override fun write(bytes: ByteArray) {
            this.bytes = bytes
        }

        override fun quarantine(): Boolean {
            bytes = null
            return true
        }
    }

    private fun seededStore(
        prompts: List<QuickPrompt> = emptyList(),
        rules: List<Rule> = emptyList(),
        readGate: CountDownLatch? = null,
    ): LibraryStore {
        val seedFile = GatedMemoryFile(initialBytes = null)
        LibraryStore(seedFile).save(QuickLibrary(prompts = prompts), rules)
        return LibraryStore(GatedMemoryFile(initialBytes = seedFile.bytes, readGate = readGate))
    }

    @Test
    fun existingPromptHydratesAfterAsyncLoadAndInsertsLiveDraft() {
        val gate = CountDownLatch(1)
        val prompt = QuickPrompt(
            id = "p-async",
            title = "Revisar PR",
            text = "Texto antigo {{date}}",
            pinSlot = 7,
        )
        val repo = LibraryRepository(seededStore(prompts = listOf(prompt), readGate = gate), scope = testScope)
        testScope.launch { repo.load() }

        var inserted: String? = null
        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                LibraryPage {
                    PromptEditorContent(
                        repo = repo,
                        promptId = prompt.id,
                        initialSlot = null,
                        onDone = {},
                        onInsert = { inserted = it },
                    )
                }
            }
        }

        // Before load completes, the editor fields are not yet shown.
        rule.onAllNodesWithText(str(R.string.prompt_save)).assertCountEquals(0)

        // Release IO load and verify hydration populates title, text, and slot 7.
        gate.countDown()
        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodesWithText(str(R.string.prompt_save)).fetchSemanticsNodes().isNotEmpty()
        }
        rule.onNodeWithText("Revisar PR").assertIsDisplayed()
        rule.onNodeWithText("Texto antigo {{date}}").assertIsDisplayed()
        rule.onNodeWithContentDescription(str(R.string.quick_slot_label, 7)).assertIsSelected()

        // Edit the live draft and tap Insert without saving first.
        rule.onNodeWithContentDescription(str(R.string.prompt_text_label))
            .performTextReplacement("Rascunho editado {{date}}")
        rule.onNode(hasText(str(R.string.prompt_insert)) and hasClickAction())
            .performScrollTo()
            .performClick()

        assertTrue(inserted != null && inserted!!.startsWith("Rascunho editado "))
    }

    @Test
    fun overLimitTitleDisablesSaveAndShowsErrorNote() {
        val prompt = QuickPrompt(id = "p-limit", title = "Curto", text = "Corpo válido")
        val repo = LibraryRepository(
            seededStore(prompts = listOf(prompt)),
            scope = testScope,
            ioDispatcher = Dispatchers.Unconfined,
        )
        testScope.launch { repo.load() }

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                LibraryPage {
                    PromptEditorContent(
                        repo = repo,
                        promptId = prompt.id,
                        initialSlot = null,
                        onDone = {},
                        onInsert = {},
                    )
                }
            }
        }

        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodesWithText(str(R.string.prompt_save)).fetchSemanticsNodes().isNotEmpty()
        }
        rule.onNode(hasText(str(R.string.prompt_save)) and hasClickAction())
            .performScrollTo()
            .assertIsEnabled()

        val tooLongTitle = "a".repeat(MAX_QUICK_TITLE_CHARS + 1)
        rule.onNodeWithContentDescription(str(R.string.prompt_title_label))
            .performScrollTo()
            .performTextReplacement(tooLongTitle)

        rule.onNodeWithText(str(R.string.prompt_error_title_too_long, MAX_QUICK_TITLE_CHARS))
            .performScrollTo()
            .assertIsDisplayed()
        rule.onNode(hasText(str(R.string.prompt_save)) and hasClickAction())
            .performScrollTo()
            .assertIsNotEnabled()
    }

    @Test
    fun slotPickerShowsAllNineChoicesAtLargeFontScaleAndSelectsSlotEight() {
        var selected = 0
        rule.setContent {
            val baseConfig = LocalConfiguration.current
            val largeConfig = Configuration(baseConfig).apply { fontScale = 1.35f }
            val baseDensity = LocalDensity.current
            CompositionLocalProvider(
                LocalConfiguration provides largeConfig,
                LocalDensity provides Density(baseDensity.density, fontScale = 1.35f),
            ) {
                PromptLensTheme(mode = ThemeMode.System) {
                    PromptSlotPicker(selectedSlot = selected, onSelect = { selected = it })
                }
            }
        }

        rule.onNodeWithText(str(R.string.prompt_slot_none)).assertIsDisplayed()
        for (slot in 1..8) {
            rule.onNodeWithContentDescription(str(R.string.quick_slot_label, slot)).assertIsDisplayed()
        }
        rule.onNodeWithContentDescription(str(R.string.quick_slot_label, 8)).performClick()
        assertEquals(8, selected)
    }

    @Test
    fun rulesRowHasNoInlineDeleteAndRuleEditorConfirmsBeforeDeleting() {
        val existingRule = Rule(id = "r1", text = "Responda em português", enabled = true)
        val repo = LibraryRepository(
            seededStore(rules = listOf(existingRule)),
            scope = testScope,
            ioDispatcher = Dispatchers.Unconfined,
        )
        testScope.launch { repo.load() }

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                val state by repo.state.collectAsStateWithLifecycle()
                LibraryPage {
                    RulesContent(repo = repo, state = state)
                }
            }
        }

        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodesWithText(existingRule.text).fetchSemanticsNodes().isNotEmpty()
        }

        // No inline delete button in the rules list row.
        rule.onAllNodes(hasText(str(R.string.rules_delete))).assertCountEquals(0)

        // Open existing rule in RuleEditor and tap Delete -> AlertDialog appears.
        rule.onNodeWithText(existingRule.text).performClick()
        rule.onNode(hasText(str(R.string.rules_delete)) and hasClickAction())
            .performScrollTo()
            .performClick()
        rule.onNodeWithText(str(R.string.rules_delete_title)).assertIsDisplayed()

        // Cancel keeps the rule intact (scoped to the confirmation dialog so it doesn't match the editor button).
        rule.onNode(
            hasText(str(R.string.action_cancel)) and hasClickAction() and hasAnyAncestor(isDialog()),
        ).performClick()
        assertEquals(1, repo.state.value.rules.size)

        // Confirm deletes the rule.
        rule.onNode(hasText(str(R.string.rules_delete)) and hasClickAction())
            .performScrollTo()
            .performClick()
        rule.onNode(hasText(str(R.string.rules_delete_confirm)) and hasClickAction()).performClick()
        assertTrue(repo.state.value.rules.isEmpty())
    }

    @Test
    fun quickPromptsTapInsertsAndEditIconOpensEditorAndEmptySlotCreates() {
        val pinned = QuickPrompt(id = "p-slot1", title = "Revisar diff", text = "Revise este diff", pinSlot = 1)
        val unpinned = QuickPrompt(id = "p-other", title = "Explicar erro", text = "Explique o stack trace", pinSlot = null)
        val state = LibraryState(
            quick = QuickLibrary(prompts = listOf(pinned, unpinned)),
            rules = emptyList(),
            status = LibraryStatus.Ready,
        )
        val inserted = mutableListOf<String>()
        val opened = mutableListOf<Pair<String?, Int?>>()

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                LibraryPage {
                    QuickPromptsContent(
                        state = state,
                        onOpenPrompt = { id, slot -> opened += id to slot },
                        onInsertPrompt = { inserted += it.id },
                    )
                }
            }
        }

        // Tapping filled slot 1 inserts in one tap without opening editor.
        rule.onNodeWithText("Revisar diff").performClick()
        assertEquals(listOf("p-slot1"), inserted)
        assertTrue(opened.isEmpty())

        // Tapping trailing edit icon opens editor for slot 1 without inserting again.
        rule.onNodeWithContentDescription(str(R.string.quick_edit_prompt_cd, "Revisar diff")).performClick()
        assertEquals(listOf("p-slot1" to 1), opened)
        assertEquals(listOf("p-slot1"), inserted)

        // Tapping unpinned prompt inserts; its edit icon opens editor.
        rule.onNodeWithText("Explicar erro").performScrollTo().performClick()
        assertEquals(listOf("p-slot1", "p-other"), inserted)
        rule.onNodeWithContentDescription(str(R.string.quick_edit_prompt_cd, "Explicar erro"))
            .performScrollTo()
            .performClick()
        assertEquals(listOf("p-slot1" to 1, "p-other" to null), opened)

        // Tapping an empty slot (slot 2) opens editor with slot 2 preselected.
        rule.onNodeWithText(str(R.string.quick_slot_label, 2)).performScrollTo().performClick()
        assertEquals(null to 2, opened.last())
    }

    @Test
    fun libraryHomeShowsOnlyActiveRows() {
        val state = LibraryState(status = LibraryStatus.Ready)
        var promptsOpened = false
        var rulesOpened = false

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                LibraryPage {
                    LibraryHomeContent(
                        state = state,
                        onOpenPrompts = { promptsOpened = true },
                        onOpenRules = { rulesOpened = true },
                        onOpenSkills = {},
                    )
                }
            }
        }

        rule.onNode(hasText(str(R.string.library_prompts_title)) and hasClickAction())
            .assertIsDisplayed()
            .performClick()
        assertTrue(promptsOpened)

        rule.onNode(hasText(str(R.string.library_rules_title)) and hasClickAction())
            .assertIsDisplayed()
            .performClick()
        assertTrue(rulesOpened)
    }

    @Test
    fun deckPassesTheCardAndUsesTheOneInFront() {
        val prompts = listOf(
            QuickPrompt(id = "a", title = "Primeiro", text = "texto a", pinSlot = 1),
            QuickPrompt(id = "b", title = "Segundo", text = "texto b", pinSlot = 2),
        )
        val used = mutableListOf<String>()
        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                LibraryPage { PromptDeck(prompts, onUse = { used += it.id }, onEdit = {}) }
            }
        }
        rule.onNodeWithTag("deck_use").performClick()
        rule.onNodeWithTag("deck_front").performTouchInput { swipeLeft() }
        rule.onNodeWithTag("deck_use").performClick()
        rule.onNodeWithContentDescription(str(R.string.deck_previous)).performClick()
        rule.onNodeWithTag("deck_use").performClick()
        assertEquals(listOf("a", "b", "a"), used)
    }
}
