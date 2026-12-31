package io.github.playertwo1.promptlens.ui.editor

import io.github.playertwo1.promptlens.core.SwarmTemplateId
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.editor.ImproveResult
import io.github.playertwo1.promptlens.editor.ImproveState
import io.github.playertwo1.promptlens.editor.ResultSource
import io.github.playertwo1.promptlens.skills.BuiltInSkills
import io.github.playertwo1.promptlens.skills.SkillSelectionMode
import io.github.playertwo1.promptlens.swarm.SwarmSelectionMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class EditorPresentationTest {

    @Test
    fun syntheticSourceMapsToSimulatedAndImprove() {
        val presentation = mapEditorAccountPresentation(
            source = ResultSource.Synthetic,
            connectFirst = true,
        )

        assertEquals(EditorAccountLabel.Simulated, presentation.label)
        assertTrue(presentation.hasConnectedAccount)
        assertEquals(EditorPrimaryAction.Improve, presentation.primaryAction)
    }

    @Test
    fun realProviderSourceMapsToProviderNameAndImprove() {
        val codex = mapEditorAccountPresentation(
            source = ResultSource.Provider("Codex"),
            connectFirst = true,
        )
        assertEquals(EditorAccountLabel.Provider("Codex"), codex.label)
        assertTrue(codex.hasConnectedAccount)
        assertEquals(EditorPrimaryAction.Improve, codex.primaryAction)

        val claude = mapEditorAccountPresentation(
            source = ResultSource.Provider("  Claude  "),
            connectFirst = true,
        )
        assertEquals(EditorAccountLabel.Provider("Claude"), claude.label)
        assertTrue(claude.hasConnectedAccount)
        assertEquals(EditorPrimaryAction.Improve, claude.primaryAction)
    }

    @Test
    fun blankProviderSourceMapsToNoneAndConnectAccountWhenConnectFirst() {
        val emptyOnHomeBlank = mapEditorAccountPresentation(
            source = ResultSource.Provider(""),
            connectFirst = true,
        )
        assertEquals(EditorAccountLabel.None, emptyOnHomeBlank.label)
        assertFalse(emptyOnHomeBlank.hasConnectedAccount)
        assertEquals(EditorPrimaryAction.ConnectAccount, emptyOnHomeBlank.primaryAction)

        val whitespaceOnHomeBlank = mapEditorAccountPresentation(
            source = ResultSource.Provider("   "),
            connectFirst = true,
        )
        assertEquals(EditorAccountLabel.None, whitespaceOnHomeBlank.label)
        assertFalse(whitespaceOnHomeBlank.hasConnectedAccount)
        assertEquals(EditorPrimaryAction.ConnectAccount, whitespaceOnHomeBlank.primaryAction)

        val noAccountConnectFirstDisabled = mapEditorAccountPresentation(
            source = ResultSource.Provider(""),
            connectFirst = false,
        )
        assertEquals(EditorAccountLabel.None, noAccountConnectFirstDisabled.label)
        assertFalse(noAccountConnectFirstDisabled.hasConnectedAccount)
        assertEquals(EditorPrimaryAction.Improve, noAccountConnectFirstDisabled.primaryAction)
    }

    @Test
    fun improveRecoveryActionMapsEveryFailureReason() {
        val openAccountsReasons = listOf(
            FailureReason.NoProvider,
            FailureReason.ReauthRequired,
            FailureReason.ChosenUnavailable,
            FailureReason.ModelRemoved,
            FailureReason.Forbidden,
            FailureReason.Refused,
        )
        openAccountsReasons.forEach { reason ->
            assertEquals(
                "Expected OpenAccounts for $reason",
                ImproveRecoveryAction.OpenAccounts,
                improveRecoveryAction(reason),
            )
        }

        val retryReasons = listOf(
            FailureReason.Offline,
            FailureReason.ServiceUnavailable,
            FailureReason.UsageLimit,
            FailureReason.Unexpected,
            FailureReason.SourceUnconfirmed,
        )
        retryReasons.forEach { reason ->
            assertEquals(
                "Expected Retry for $reason",
                ImproveRecoveryAction.Retry,
                improveRecoveryAction(reason),
            )
        }

        val openContextReasons = listOf(
            FailureReason.SourceBlocked,
            FailureReason.OriginsChanged,
            FailureReason.RequestTooLarge,
        )
        openContextReasons.forEach { reason ->
            assertEquals(
                "Expected OpenContext for $reason",
                ImproveRecoveryAction.OpenContext,
                improveRecoveryAction(reason),
            )
        }

        val openModesReasons = listOf(
            FailureReason.SkillUnavailable,
            FailureReason.SwarmUnavailable,
        )
        openModesReasons.forEach { reason ->
            assertEquals(
                "Expected OpenModes for $reason",
                ImproveRecoveryAction.OpenModes,
                improveRecoveryAction(reason),
            )
        }

        val dismissReasons = listOf(
            FailureReason.OutputLimit,
            FailureReason.RedactionFailed,
        )
        dismissReasons.forEach { reason ->
            assertEquals(
                "Expected Dismiss for $reason",
                ImproveRecoveryAction.Dismiss,
                improveRecoveryAction(reason),
            )
        }
        assertEquals(
            FailureReason.entries.size,
            openAccountsReasons.size +
                retryReasons.size +
                openContextReasons.size +
                openModesReasons.size +
                dismissReasons.size,
        )
    }

    @Test
    fun canImproveDraftDisablesWhileRunningOrInvalid() {
        assertTrue(canImproveDraft("corrigir busca", hasMissingVariables = false, operation = ImproveState.Idle))
        assertTrue(
            canImproveDraft(
                "corrigir busca",
                hasMissingVariables = false,
                operation = ImproveState.Failed(FailureReason.Offline),
            ),
        )
        assertTrue(
            canImproveDraft(
                "corrigir busca",
                hasMissingVariables = false,
                operation = ImproveState.Done(
                    ImproveResult("id", 1L, "resultado", ResultSource.Synthetic, sensitive = false),
                ),
            ),
        )
        assertFalse(
            canImproveDraft(
                "corrigir busca",
                hasMissingVariables = false,
                operation = ImproveState.Running("op-1"),
            ),
        )
        assertFalse(canImproveDraft("   ", hasMissingVariables = false, operation = ImproveState.Idle))
        assertFalse(canImproveDraft("corrigir {{var}}", hasMissingVariables = true, operation = ImproveState.Idle))
        assertFalse(
            canImproveDraft(
                "corrigir busca",
                hasMissingVariables = false,
                operation = ImproveState.Idle,
                hasPendingClarify = true,
            ),
        )
        assertFalse(
            canImproveDraft(
                "corrigir busca",
                hasMissingVariables = false,
                operation = ImproveState.Idle,
                skillSelection = SkillSelectionMode.Combined(emptyList()),
            ),
        )
        assertFalse(
            canImproveDraft(
                "corrigir busca",
                hasMissingVariables = false,
                operation = ImproveState.Idle,
                swarmSelection = SwarmSelectionMode.Combined(emptyList()),
            ),
        )
        assertTrue(
            canImproveDraft(
                "corrigir busca",
                hasMissingVariables = false,
                operation = ImproveState.Idle,
                skillSelection = SkillSelectionMode.Combined(listOf(BuiltInSkills.REVIEW)),
                swarmSelection = SwarmSelectionMode.Combined(listOf(SwarmTemplateId.SwarmParallelImpl)),
            ),
        )
    }

    @Test
    fun formatCompactDirectivesSummaryOmitsWhenBothOffAndFormatsActive() {
        val labels = CompactDirectivesLabels(
            skills = "Skills",
            swarm = "Enxame",
            auto = "Automático",
            combined = "Combinado",
        )
        assertNull(
            formatCompactDirectivesSummary(
                skillSelection = SkillSelectionMode.Off,
                swarmSelection = SwarmSelectionMode.Off,
                labels = labels,
                resolveSkillName = { it },
                resolveSwarmName = { it.wireName },
            ),
        )
        assertEquals(
            "Skills: Planejar + Revisar · Enxame: Paralelo",
            formatCompactDirectivesSummary(
                skillSelection = SkillSelectionMode.Combined(listOf("plan", "review")),
                swarmSelection = SwarmSelectionMode.Manual(SwarmTemplateId.SwarmParallelImpl),
                labels = labels,
                resolveSkillName = { if (it == "plan") "Planejar" else "Revisar" },
                resolveSwarmName = { "Paralelo" },
            ),
        )
        assertEquals(
            "Enxame: Automático",
            formatCompactDirectivesSummary(
                skillSelection = SkillSelectionMode.Off,
                swarmSelection = SwarmSelectionMode.Auto,
                labels = labels,
                resolveSkillName = { it },
                resolveSwarmName = { it.wireName },
            ),
        )
    }
}
