package io.github.playertwo1.promptlens.ui.project

import android.content.ClipboardManager
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.github.GitHubDeviceCodePrompt
import io.github.playertwo1.promptlens.sources.GitHubLinkState
import io.github.playertwo1.promptlens.sources.GitHubSourceAccount
import io.github.playertwo1.promptlens.sources.GitHubStep
import io.github.playertwo1.promptlens.ui.components.LineField
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class GitHubScreensTest {

    @get:Rule
    val rule = createComposeRule()

    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private fun str(id: Int): String = context.getString(id)

    @Test
    fun projectDeviceCodeSupportsCopyAndReportsBrowserFailure() {
        var cancelled = false
        val prompt = GitHubDeviceCodePrompt(
            deviceCode = "dev-code",
            userCode = "PROJ-9012",
            verificationUri = "https://github.com/login/device",
            expiresInSeconds = 900,
            intervalSeconds = 5,
        )

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.Light) {
                DeviceCode(
                    prompt = prompt,
                    onCancel = { cancelled = true },
                    onOpenBrowser = { false },
                )
            }
        }

        rule.onNode(hasText("PROJ-9012")).assertIsDisplayed()
        rule.onNode(hasText(str(R.string.github_device_copy_code))).assertIsDisplayed().performClick()
        rule.onNode(hasText(str(R.string.github_device_code_copied))).assertIsDisplayed()

        val clipboard = context.getSystemService(ClipboardManager::class.java)
        assertEquals("PROJ-9012", clipboard?.primaryClip?.getItemAt(0)?.text?.toString())

        rule.onNode(hasText(str(R.string.github_device_open_browser))).assertIsEnabled().performClick()
        rule.onNode(hasText(str(R.string.failure_browser))).assertIsDisplayed()

        rule.onNode(hasText(str(R.string.github_device_cancel))).performClick()
        assertTrue(cancelled)
    }

    @Test
    fun projectDeviceCodeRejectsInvalidVerificationUrl() {
        var opened = false
        val prompt = GitHubDeviceCodePrompt(
            deviceCode = "dev-code",
            userCode = "SAFE-0001",
            verificationUri = "http://insecure.example.com/device",
            expiresInSeconds = 900,
            intervalSeconds = 5,
        )

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.Light) {
                DeviceCode(
                    prompt = prompt,
                    onCancel = {},
                    onOpenBrowser = {
                        opened = true
                        true
                    },
                )
            }
        }

        rule.onNode(hasText(str(R.string.github_device_invalid_url))).assertIsDisplayed()
        rule.onNode(hasText(str(R.string.github_device_open_browser))).assertIsNotEnabled()
        assertFalse(opened)
    }

    @Test
    fun accountChipsWrapCleanlyAtNarrowWidthAndLargeFontScale() {
        val account = GitHubSourceAccount(id = "1", login = "octocat-very-long-account-name")
        val state = GitHubLinkState(
            step = GitHubStep.Repositories,
            projectId = "p1",
            account = account,
        )

        rule.setContent {
            val base = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(base.density, fontScale = 2.0f)) {
                PromptLensTheme(mode = ThemeMode.Light) {
                    Box(modifier = Modifier.width(320.dp)) {
                        AccountChips(
                            state = state,
                            accounts = listOf(account),
                            onUse = {},
                            onOther = {},
                        )
                    }
                }
            }
        }

        val loginNode = rule.onNode(hasText(account.login))
        val changeNode = rule.onNode(hasText(str(R.string.gh_change_account)))
        loginNode.assertIsDisplayed()
        changeNode.assertIsDisplayed()

        val loginBounds = loginNode.fetchSemanticsNode().boundsInRoot
        val changeBounds = changeNode.fetchSemanticsNode().boundsInRoot
        assertTrue("Account chip should have positive width", loginBounds.width > 0f)
        assertTrue("Change account chip should have positive width", changeBounds.width > 0f)
        assertTrue(
            "Change account chip should wrap below login chip at 320dp and 200% font scale",
            changeBounds.top >= loginBounds.bottom,
        )
    }

    @Test
    fun filesHeaderChipsWrapCleanlyAtNarrowWidthAndLargeFontScale() {
        val state = GitHubLinkState(
            step = GitHubStep.Files,
            projectId = "p1",
            branch = "feature/extract-github-auth-components",
            commit = "abcdef1234567890",
        )

        rule.setContent {
            val base = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(base.density, fontScale = 2.0f)) {
                PromptLensTheme(mode = ThemeMode.Light) {
                    Box(modifier = Modifier.width(320.dp)) {
                        FilesHeaderChips(
                            state = state,
                            onSelectBranch = {},
                            onMoreBranches = {},
                        )
                    }
                }
            }
        }

        val branchNode = rule.onNode(hasText("feature/extract-github-auth-components"))
        val shaNode = rule.onNode(hasText("abcdef1"))
        branchNode.assertIsDisplayed()
        shaNode.assertIsDisplayed()

        val branchBounds = branchNode.fetchSemanticsNode().boundsInRoot
        val shaBounds = shaNode.fetchSemanticsNode().boundsInRoot
        assertTrue("Branch chip should have positive width", branchBounds.width > 0f)
        assertTrue("Commit SHA chip should have positive width", shaBounds.width > 0f)
        assertTrue(
            "Commit SHA chip should wrap below branch chip at 320dp and 200% font scale",
            shaBounds.top >= branchBounds.bottom,
        )
    }

    @Test
    fun sharedSecretLineFieldTogglesVisibilitySubmitsOnImeDoneAndResetsMaskOnClear() {
        var value by mutableStateOf("")
        val submitted = mutableListOf<String>()

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.Light) {
                LineField(
                    value = value,
                    onChange = { value = it },
                    label = str(R.string.claude_key_label),
                    secret = true,
                    onDone = {
                        if (value.isNotBlank()) {
                            submitted += value
                            value = ""
                        }
                    },
                )
            }
        }

        val input = rule.onNode(hasSetTextAction())
        input.performTextInput("sk-ant-sample-key")
        rule.onNode(hasContentDescription(str(R.string.github_token_show_cd))).performClick()
        rule.onNode(hasContentDescription(str(R.string.github_token_hide_cd))).assertIsDisplayed()
        input.assertTextContains("sk-ant-sample-key")

        input.performImeAction()
        assertEquals(listOf("sk-ant-sample-key"), submitted)
        input.assertTextContains("")
        rule.onNode(hasContentDescription(str(R.string.github_token_show_cd))).assertIsDisplayed()
    }
}
