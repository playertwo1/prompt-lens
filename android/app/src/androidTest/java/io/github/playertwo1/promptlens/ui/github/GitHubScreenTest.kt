package io.github.playertwo1.promptlens.ui.github

import android.content.ClipboardManager
import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.github.GitHubAccount
import io.github.playertwo1.promptlens.github.GitHubAccountState
import io.github.playertwo1.promptlens.github.GitHubCommitProposal
import io.github.playertwo1.promptlens.github.GitHubDeviceCodePrompt
import io.github.playertwo1.promptlens.github.GitHubProjectContext
import io.github.playertwo1.promptlens.github.GitHubRepoSummary
import io.github.playertwo1.promptlens.github.GitHubWorkspaceState
import io.github.playertwo1.promptlens.project.ProjectChangeset
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class GitHubScreenTest {

    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private fun str(id: Int): String = rule.activity.getString(id)
    private fun str(id: Int, vararg args: Any): String = rule.activity.getString(id, *args)

    @Test
    fun unsafeVerificationUrlShowsInlineErrorAndDisablesOpenBrowser() {
        var browserOpened = false
        val accountState = GitHubAccountState(
            deviceCodePrompt = GitHubDeviceCodePrompt(
                deviceCode = "dev-code",
                userCode = "ABCD-1234",
                verificationUri = "http://evil.example.com/login",
                expiresInSeconds = 900,
                intervalSeconds = 5,
            ),
        )

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                GitHubPanel(
                    accountState = accountState,
                    workspaceState = GitHubWorkspaceState(),
                    onConnectToken = {},
                    onDisconnect = {},
                    onSelectRepo = {},
                    onApproveAndPublish = { _, _, _, _ -> },
                    onCancelProposal = {},
                    deviceFlowEnabled = true,
                    onStartDeviceFlow = {},
                    onOpenBrowser = {
                        browserOpened = true
                        true
                    },
                )
            }
        }

        rule.onNode(hasText(str(R.string.github_device_invalid_url))).assertIsDisplayed()
        rule.onNode(hasText(str(R.string.github_device_open_browser))).assertIsNotEnabled()
        assertFalse(browserOpened)
    }

    @Test
    fun openBrowserStaysEnabledWhileWaitingForDeviceAuthorization() {
        var openedUrl: String? = null
        val accountState = GitHubAccountState(
            isConnecting = true,
            deviceCodePrompt = GitHubDeviceCodePrompt(
                deviceCode = "dev-code",
                userCode = "ABCD-1234",
                verificationUri = "https://github.com/login/device",
                expiresInSeconds = 900,
                intervalSeconds = 5,
            ),
        )

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                GitHubPanel(
                    accountState = accountState,
                    workspaceState = GitHubWorkspaceState(),
                    onConnectToken = {},
                    onDisconnect = {},
                    onSelectRepo = {},
                    onApproveAndPublish = { _, _, _, _ -> },
                    onCancelProposal = {},
                    deviceFlowEnabled = true,
                    onStartDeviceFlow = {},
                    onOpenBrowser = { url ->
                        openedUrl = url
                        true
                    },
                )
            }
        }

        rule.onNode(hasText(str(R.string.github_device_open_browser))).assertIsEnabled().performClick()
        assertEquals("https://github.com/login/device", openedUrl)
    }

    @Test
    fun deviceCodeCopyButtonAndTapCopyCodeToClipboard() {
        val accountState = GitHubAccountState(
            deviceCodePrompt = GitHubDeviceCodePrompt(
                deviceCode = "dev-code",
                userCode = "WXYZ-5678",
                verificationUri = "https://github.com/login/device",
                expiresInSeconds = 900,
                intervalSeconds = 5,
            ),
        )

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                GitHubPanel(
                    accountState = accountState,
                    workspaceState = GitHubWorkspaceState(),
                    onConnectToken = {},
                    onDisconnect = {},
                    onSelectRepo = {},
                    onApproveAndPublish = { _, _, _, _ -> },
                    onCancelProposal = {},
                    deviceFlowEnabled = true,
                    onStartDeviceFlow = {},
                    onOpenBrowser = { true },
                )
            }
        }

        rule.onNode(hasText("WXYZ-5678")).assertIsDisplayed().performClick()
        rule.onNode(hasText(str(R.string.github_device_code_copied))).assertIsDisplayed()
        val clipboard = rule.activity.getSystemService(ClipboardManager::class.java)
        assertEquals("WXYZ-5678", clipboard?.primaryClip?.getItemAt(0)?.text?.toString())
    }

    @Test
    fun openBrowserFailureShowsInlineBrowserError() {
        val accountState = GitHubAccountState(
            deviceCodePrompt = GitHubDeviceCodePrompt(
                deviceCode = "dev-code",
                userCode = "ABCD-1234",
                verificationUri = "https://github.com/login/device",
                expiresInSeconds = 900,
                intervalSeconds = 5,
            ),
        )

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                GitHubPanel(
                    accountState = accountState,
                    workspaceState = GitHubWorkspaceState(),
                    onConnectToken = {},
                    onDisconnect = {},
                    onSelectRepo = {},
                    onApproveAndPublish = { _, _, _, _ -> },
                    onCancelProposal = {},
                    deviceFlowEnabled = true,
                    onStartDeviceFlow = {},
                    onOpenBrowser = { false },
                )
            }
        }

        rule.onNode(hasText(str(R.string.github_device_open_browser))).assertIsEnabled().performClick()
        rule.onNode(hasText(str(R.string.failure_browser))).assertIsDisplayed()
    }

    @Test
    fun patInputSubmitsOnImeDoneAndResetsVisibilityToMasked() {
        val submittedTokens = mutableListOf<String>()
        val testToken = "pat_" + "ime_done_secret"

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                GitHubPanel(
                    accountState = GitHubAccountState(),
                    workspaceState = GitHubWorkspaceState(),
                    onConnectToken = { submittedTokens += it },
                    onDisconnect = {},
                    onSelectRepo = {},
                    onApproveAndPublish = { _, _, _, _ -> },
                    onCancelProposal = {},
                    deviceFlowEnabled = false,
                )
            }
        }

        val input = rule.onNode(hasSetTextAction())
        // Blank input does not submit on IME Done
        input.performImeAction()
        assertTrue(submittedTokens.isEmpty())

        input.performTextInput(testToken)
        rule.onNode(hasContentDescription(str(R.string.github_token_show_cd))).performClick()
        rule.onNode(hasContentDescription(str(R.string.github_token_hide_cd))).assertIsDisplayed()

        input.performImeAction()
        assertEquals(listOf(testToken), submittedTokens)
        input.assertTextContains("")
        rule.onNode(hasContentDescription(str(R.string.github_token_show_cd))).assertIsDisplayed()
    }

    @Test
    fun patInputMasksByDefaultTogglesVisibilityAndClearsOnSubmit() {
        var submittedToken: String? = null
        val testToken = "pat_" + "sample_secret_value"

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                GitHubPanel(
                    accountState = GitHubAccountState(),
                    workspaceState = GitHubWorkspaceState(),
                    onConnectToken = { submittedToken = it },
                    onDisconnect = {},
                    onSelectRepo = {},
                    onApproveAndPublish = { _, _, _, _ -> },
                    onCancelProposal = {},
                    deviceFlowEnabled = false,
                )
            }
        }

        val input = rule.onNode(hasSetTextAction())
        input.performTextInput(testToken)
        // Toggle visibility to show and then back to hide
        rule.onNode(hasContentDescription(str(R.string.github_token_show_cd))).performClick()
        rule.onNode(hasContentDescription(str(R.string.github_token_hide_cd))).assertIsDisplayed()
        input.assertTextContains(testToken)

        // Submit clears field and invokes callback with the entered token
        rule.onNode(hasText(str(R.string.github_connect_pat)) and !hasSetTextAction()).performClick()
        assertEquals(testToken, submittedToken)
        input.assertTextContains("")
    }

    @Test
    fun busyStateDisablesMutatingActions() {
        val account = GitHubAccount(login = "octocat", scopes = listOf("repo"))
        val proposal = sampleProposal("hash-busy")

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                GitHubPanel(
                    accountState = GitHubAccountState(account = account, isConnecting = true),
                    workspaceState = GitHubWorkspaceState(isLoading = true, pendingProposal = proposal),
                    onConnectToken = {},
                    onDisconnect = {},
                    onSelectRepo = {},
                    onApproveAndPublish = { _, _, _, _ -> },
                    onCancelProposal = {},
                    deviceFlowEnabled = false,
                )
            }
        }

        rule.onNode(hasText(str(R.string.github_disconnect))).assertIsNotEnabled()
        rule.onNode(hasText(str(R.string.github_proposal_approve_push))).assertIsNotEnabled()
        rule.onNode(hasText(str(R.string.github_proposal_cancel))).assertIsNotEnabled()
    }

    @Test
    fun disconnectRequiresDialogConfirmation() {
        var disconnected = false
        val account = GitHubAccount(login = "octocat", scopes = listOf("repo"))

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                GitHubPanel(
                    accountState = GitHubAccountState(account = account),
                    workspaceState = GitHubWorkspaceState(),
                    onConnectToken = {},
                    onDisconnect = { disconnected = true },
                    onSelectRepo = {},
                    onApproveAndPublish = { _, _, _, _ -> },
                    onCancelProposal = {},
                    deviceFlowEnabled = false,
                )
            }
        }

        rule.onNode(hasText(str(R.string.github_disconnect))).performClick()
        rule.onNode(hasText(str(R.string.github_disconnect_title, "octocat"))).assertIsDisplayed()

        // Cancel dismisses dialog without disconnecting
        rule.onNode(hasText(str(R.string.action_cancel))).performClick()
        assertFalse(disconnected)

        // Confirm disconnects
        rule.onNode(hasText(str(R.string.github_disconnect))).performClick()
        rule.onNode(hasText(str(R.string.github_disconnect_confirm)) and hasAnyAncestor(isDialog())).performClick()
        assertTrue(disconnected)
    }

    @Test
    fun proposalChangeResetsPrTitleAndBodyInputs() {
        var workspaceState by mutableStateOf(
            GitHubWorkspaceState(pendingProposal = sampleProposal("hash-one")),
        )

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                GitHubPanel(
                    accountState = GitHubAccountState(),
                    workspaceState = workspaceState,
                    onConnectToken = {},
                    onDisconnect = {},
                    onSelectRepo = {},
                    onApproveAndPublish = { _, _, _, _ -> },
                    onCancelProposal = {},
                    deviceFlowEnabled = false,
                )
            }
        }

        rule.onNode(hasText(str(R.string.github_pr_create_title))).performTextInput("Old PR title")
        rule.onNode(hasText(str(R.string.github_pr_body_label))).performTextInput("Old PR body")

        rule.runOnUiThread {
            workspaceState = GitHubWorkspaceState(pendingProposal = sampleProposal("hash-two"))
        }
        rule.waitForIdle()

        rule.onNode(hasText(str(R.string.github_pr_create_title))).assertTextContains("")
        rule.onNode(hasText(str(R.string.github_pr_body_label))).assertTextContains("")
    }

    @Test
    fun authorizedReposRendersEmptyStateAndActiveSelectionIndicator() {
        val account = GitHubAccount(login = "octocat", scopes = listOf("repo"))
        val repoA = GitHubRepoSummary(
            id = 1L,
            owner = "octocat",
            name = "alpha",
            fullName = "octocat/alpha",
            defaultBranch = "main",
            isPrivate = false,
        )
        val repoB = GitHubRepoSummary(
            id = 2L,
            owner = "octocat",
            name = "beta",
            fullName = "octocat/beta",
            defaultBranch = "develop",
            isPrivate = true,
        )
        var accountState by mutableStateOf(GitHubAccountState(account = account, authorizedRepos = emptyList()))
        var workspaceState by mutableStateOf(GitHubWorkspaceState())

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                GitHubPanel(
                    accountState = accountState,
                    workspaceState = workspaceState,
                    onConnectToken = {},
                    onDisconnect = {},
                    onSelectRepo = {},
                    onApproveAndPublish = { _, _, _, _ -> },
                    onCancelProposal = {},
                    deviceFlowEnabled = false,
                )
            }
        }

        rule.onNode(hasText(str(R.string.github_repos_empty_title))).assertIsDisplayed()
        rule.onNode(hasText(str(R.string.github_repos_empty_body))).assertIsDisplayed()

        rule.runOnUiThread {
            accountState = GitHubAccountState(account = account, authorizedRepos = listOf(repoA, repoB))
            workspaceState = GitHubWorkspaceState(
                selectedRepo = repoB,
                activeContext = GitHubProjectContext(
                    accountLogin = "octocat",
                    owner = "octocat",
                    repo = "beta",
                    defaultBranch = "develop",
                    branch = "develop",
                    headSha = "1234567890abcdef",
                ),
            )
        }
        rule.waitForIdle()

        rule.onNode(hasText("octocat/alpha")).assertIsDisplayed().assertIsEnabled()
        rule.onNode(hasText("octocat/beta")).assertIsDisplayed().assertIsSelected()
        rule.onNode(hasContentDescription(str(R.string.github_repo_selected_cd))).assertIsDisplayed()
    }

    @Test
    fun refreshReposButtonTriggersCallbackInEmptyAndPopulatedStates() {
        val account = GitHubAccount(login = "octocat", scopes = listOf("repo"))
        val repoA = GitHubRepoSummary(
            id = 1L,
            owner = "octocat",
            name = "alpha",
            fullName = "octocat/alpha",
            defaultBranch = "main",
            isPrivate = false,
        )
        var accountState by mutableStateOf(GitHubAccountState(account = account, authorizedRepos = emptyList()))
        var refreshClicks = 0

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                GitHubPanel(
                    accountState = accountState,
                    workspaceState = GitHubWorkspaceState(),
                    onConnectToken = {},
                    onDisconnect = {},
                    onSelectRepo = {},
                    onApproveAndPublish = { _, _, _, _ -> },
                    onCancelProposal = {},
                    deviceFlowEnabled = false,
                    onRefreshRepos = { refreshClicks++ },
                )
            }
        }

        rule.onNode(hasText(str(R.string.github_repos_refresh))).assertIsDisplayed().assertIsEnabled().performClick()
        assertEquals(1, refreshClicks)

        rule.runOnUiThread {
            accountState = GitHubAccountState(account = account, authorizedRepos = listOf(repoA))
        }
        rule.waitForIdle()

        rule.onNode(hasText(str(R.string.github_repos_refresh))).assertIsDisplayed().assertIsEnabled().performClick()
        assertEquals(2, refreshClicks)
    }

    @Test
    fun refreshingReposStateDisablesRefreshAndDisconnectActions() {
        val account = GitHubAccount(login = "octocat", scopes = listOf("repo"))

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                GitHubPanel(
                    accountState = GitHubAccountState(
                        account = account,
                        authorizedRepos = emptyList(),
                        isRefreshingRepos = true,
                    ),
                    workspaceState = GitHubWorkspaceState(),
                    onConnectToken = {},
                    onDisconnect = {},
                    onSelectRepo = {},
                    onApproveAndPublish = { _, _, _, _ -> },
                    onCancelProposal = {},
                    deviceFlowEnabled = false,
                    onRefreshRepos = {},
                )
            }
        }

        rule.onNode(hasText(str(R.string.github_disconnect))).assertIsNotEnabled()
        rule.onNode(hasText(str(R.string.github_repos_refresh))).assertIsNotEnabled()
    }

    private fun sampleProposal(hash: String): GitHubCommitProposal = GitHubCommitProposal(
        accountLogin = "octocat",
        owner = "octocat",
        repo = "alpha",
        defaultBranch = "main",
        baseBranch = "main",
        baseSha = "abcdef1234567890",
        workingBranch = "prompt-lens/update",
        commitMessage = "Update README",
        changeset = ProjectChangeset(
            id = "cs-$hash",
            projectId = "proj-1",
            sessionId = "sess-1",
            changes = emptyList(),
        ),
        editApprovalHash = "edit-$hash",
        pushApprovalBindingHash = hash,
    )
}
