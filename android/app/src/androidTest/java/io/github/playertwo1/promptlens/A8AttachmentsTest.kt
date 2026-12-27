package io.github.playertwo1.promptlens

import android.app.Activity
import android.app.Instrumentation
import android.content.ComponentName
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.DraftAttachOutcome
import io.github.playertwo1.promptlens.agent.FakeAgent
import io.github.playertwo1.promptlens.agent.FunctionChoice
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.agent.ProviderRegistry
import io.github.playertwo1.promptlens.editor.Attachment
import io.github.playertwo1.promptlens.editor.AttachmentKind
import io.github.playertwo1.promptlens.editor.AttachmentReader
import io.github.playertwo1.promptlens.editor.ContentResolverAttachmentSource
import io.github.playertwo1.promptlens.editor.ReadOutcome
import io.github.playertwo1.promptlens.editor.RejectReason
import io.github.playertwo1.promptlens.overlay.OverlayDocumentPickerActivity
import java.util.UUID
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Provas instrumentadas da fatia A8 (A8.1–A8.6) no emulador com TestAttachmentProvider e FakeAgent.
 */
@RunWith(AndroidJUnit4::class)
class A8AttachmentsTest {

    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    private val graph get() = (rule.activity.application as PromptLensApp).graph

    private fun str(id: Int, vararg args: Any): String = rule.activity.getString(id, *args)

    private fun tab(label: Int) = rule.onNode(hasText(str(label)) and hasClickAction())

    private fun currentSession() = graph.sessions.sessions.value.firstOrNull()

    private fun lastAssistantState(): MessageState? =
        currentSession()?.messages?.lastOrNull { it.role == AgentRole.Assistant }?.state

    @Before
    fun resetState() {
        TestAttachmentProvider.clear()
        val agent = simulatedAgent()
        agent.clearScripts()
        graph.sessions.sessions.value.forEach { graph.sessions.deleteSession(it.id) }
        graph.agentPreferences.paused.value.forEach { graph.agentPreferences.setPaused(it, paused = false) }
        runBlocking { agent.connect { } }
        // Destino fixo: outra classe pode ter deixado outro modelo escolhido.
        graph.agentPreferences.setConversation(
            FunctionChoice(AccountRef(ProviderRegistry.SIMULATED_PROVIDER_ID, FakeAgent.ACCOUNT_ID), "simulado-padrao"),
        )
    }

    @After
    fun cleanProvider() {
        TestAttachmentProvider.clear()
    }

    private fun openNewConversation(): String {
        tab(R.string.area_agentes).performClick()
        rule.onNode(hasText(str(R.string.agents_new_conversation)) and hasClickAction()).performClick()
        rule.waitUntil(timeoutMillis = 5_000) { currentSession() != null }
        return currentSession()!!.id
    }

    private fun readAndAttachToSession(sessionId: String, key: String, name: String, content: String): ReadOutcome {
        val uri = TestAttachmentProvider.put(key, name, content)
        val reader = AttachmentReader(ContentResolverAttachmentSource(rule.activity.contentResolver))
        val outcome = runBlocking { reader.read(uri.toString()) }
        if (outcome is ReadOutcome.Ok) {
            val rev = graph.sessions.sessions.value.first { it.id == sessionId }.draftRevision
            graph.sessions.addDraftAttachment(
                sessionId = sessionId,
                expectedRevision = rev,
                attachment = Attachment(UUID.randomUUID().toString(), outcome.name, AttachmentKind.File, outcome.text),
            )
        }
        return outcome
    }

    @Test
    fun a8_1_manifestHasNoStoragePermissionsAndPickerActivityIsNotExported() {
        val pkg = rule.activity.packageManager.getPackageInfo(
            rule.activity.packageName,
            PackageManager.GET_PERMISSIONS,
        )
        val perms = pkg.requestedPermissions?.toSet().orEmpty()
        val forbidden = setOf(
            "android.permission.READ_EXTERNAL_STORAGE",
            "android.permission.WRITE_EXTERNAL_STORAGE",
            "android.permission.READ_MEDIA_IMAGES",
            "android.permission.READ_MEDIA_VIDEO",
            "android.permission.READ_MEDIA_AUDIO",
            "android.permission.MANAGE_EXTERNAL_STORAGE",
        )
        assertTrue("Permissão de armazenamento encontrada: ${perms.intersect(forbidden)}", perms.intersect(forbidden).isEmpty())

        val pickerInfo = rule.activity.packageManager.getActivityInfo(
            ComponentName(rule.activity, OverlayDocumentPickerActivity::class.java),
            0,
        )
        assertFalse("OverlayDocumentPickerActivity não pode ser exportada", pickerInfo.exported)
    }

    @Test
    fun a8_3_fullScreenAttachmentPreviewMaskingConfirmAndHistory() {
        val before = simulatedRequests()
        val secret = "sk-testsecret1234567890abcdef1234"
        simulatedAgent().enqueue(
            FakeAgent.Script.success("[Simulado] Analisado.", chunks = 1, delayMs = 5),
            FakeAgent.Script.success("[Simulado] Turno 2.", chunks = 1, delayMs = 5),
        )
        val sessionId = openNewConversation()
        val outcome = readAndAttachToSession(sessionId, "doc1", "segredo.txt", "token=$secret\nlinha normal")
        assertTrue(outcome is ReadOutcome.Ok)

        // Escolher o documento não envia nada.
        assertEquals(before, simulatedRequests())
        rule.onNode(hasText("segredo.txt", substring = true)).assertIsDisplayed()
        rule.onNode(hasText(str(R.string.conversa_attach_history_note))).assertIsDisplayed()

        rule.onNode(hasSetTextAction()).performTextInput("analise")
        rule.onNode(hasText(str(R.string.conversa_send)) and hasClickAction()).clickWhenSettled()

        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodes(hasText(str(R.string.conversa_preview_title))).fetchSemanticsNodes().isNotEmpty() &&
                rule.onAllNodes(hasText("Simulado · Simulado padrão")).fetchSemanticsNodes().isNotEmpty()
        }
        rule.onNode(hasText(str(R.string.conversa_preview_title))).assertIsDisplayed()
        rule.onNode(hasText("segredo.txt", substring = true)).assertIsDisplayed()
        assertTrue(rule.onAllNodes(hasText(secret, substring = true)).fetchSemanticsNodes().isEmpty())
        assertEquals(before, simulatedRequests())

        // Cancelar a prévia não envia.
        rule.onNode(hasText(str(R.string.action_cancel)) and hasClickAction()).performClick()
        assertEquals(before, simulatedRequests())

        // Abrir prévia de novo e confirmar envio.
        rule.onNode(hasText(str(R.string.conversa_send)) and hasClickAction()).clickWhenSettled()
        rule.onNode(hasText(str(R.string.conversa_preview_confirm)) and hasClickAction()).performClick()
        rule.waitUntil(timeoutMillis = 10_000) { lastAssistantState() == MessageState.Completed }

        assertEquals(before + 1, simulatedRequests())
        val sentTurn1 = simulatedAgent().receivedRequests.last().history.last().text
        assertTrue(sentTurn1.contains("linha normal"))
        assertFalse(sentTurn1.contains(secret))

        // Bolha mostra o chip sem despejar o conteúdo do arquivo.
        rule.onNode(hasText("segredo.txt", substring = true)).assertIsDisplayed()
        assertTrue(rule.onAllNodes(hasText("linha normal", substring = true)).fetchSemanticsNodes().isEmpty())

        // Turno 2 não reenvia o conteúdo do anexo.
        rule.onNode(hasSetTextAction()).typeWhenSettled("e agora?")
        rule.onNode(hasText(str(R.string.conversa_send)) and hasClickAction()).clickWhenSettled()
        rule.waitUntil(timeoutMillis = 10_000) {
            currentSession()?.messages?.size == 4 && lastAssistantState() == MessageState.Completed
        }
        val turn2History = simulatedAgent().receivedRequests.last().history
        assertTrue(turn2History.none { it.text.contains("linha normal") })
    }

    @Test
    fun a8_3_removingChipWithdrawsAttachmentFromNextSend() {
        val before = simulatedRequests()
        simulatedAgent().enqueue(FakeAgent.Script.success("[Simulado] Só texto.", chunks = 1, delayMs = 5))
        val sessionId = openNewConversation()
        readAndAttachToSession(sessionId, "doc2", "remover.txt", "CONTEUDO_REMOVIDO_999")

        rule.onNodeWithContentDescription(str(R.string.remove_attachment_cd, "remover.txt")).performClick()
        rule.waitForIdle()
        assertTrue(currentSession()!!.draftAttachments.isEmpty())

        rule.onNode(hasSetTextAction()).performTextInput("apenas texto")
        rule.onNode(hasText(str(R.string.conversa_send)) and hasClickAction()).clickWhenSettled()
        rule.waitUntil(timeoutMillis = 10_000) { lastAssistantState() == MessageState.Completed }

        assertEquals(before + 1, simulatedRequests())
        val sent = simulatedAgent().receivedRequests.last().history.last().text
        assertFalse(sent.contains("CONTEUDO_REMOVIDO_999"))
    }

    @Test
    fun a8_4_accountsShowsAllowedCapabilitiesAndDisabledMobileToolsWithReason() {
        tab(R.string.area_configuracoes_short).performClick()
        rule.onNode(hasText(str(R.string.settings_accounts)) and hasClickAction()).performClick()
        rule.onNode(hasText(str(R.string.cap_attach_text), substring = true)).performScrollTo().assertIsDisplayed()
        rule.onNode(hasText(str(R.string.contas_no_tools))).performScrollTo().assertIsDisplayed()
    }

    @Test
    fun a8_5_networkLossMarksUncertainAndExplicitResendKeepsAttachmentAndAccount() {
        val before = simulatedRequests()
        simulatedAgent().enqueue(
            FakeAgent.Script.networkLost("[Simulado] Parcial"),
            FakeAgent.Script.success("[Simulado] Recuperado", chunks = 1, delayMs = 5),
        )
        val sessionId = openNewConversation()
        readAndAttachToSession(sessionId, "doc3", "rede.txt", "DADOS_REDE_EMULADOR")
        rule.onNode(hasSetTextAction()).performTextInput("verifique")
        rule.onNode(hasText(str(R.string.conversa_send)) and hasClickAction()).clickWhenSettled()
        rule.onNode(hasText(str(R.string.conversa_preview_confirm)) and hasClickAction()).performClick()

        rule.waitUntil(timeoutMillis = 10_000) { lastAssistantState() == MessageState.Uncertain }
        assertEquals(before + 1, simulatedRequests())
        rule.onNode(hasText(str(R.string.conversa_uncertain))).assertIsDisplayed()

        // Reenvio só por toque explícito.
        rule.onNode(hasText(str(R.string.conversa_retry)) and hasClickAction()).performClick()
        rule.waitUntil(timeoutMillis = 10_000) { lastAssistantState() == MessageState.Completed }

        assertEquals(before + 2, simulatedRequests())
        val req1 = simulatedAgent().receivedRequests[simulatedAgent().receivedRequests.size - 2]
        val req2 = simulatedAgent().receivedRequests.last()
        assertEquals(req1.account, req2.account)
        assertEquals(req1.history.last().text, req2.history.last().text)
        assertEquals(2, currentSession()!!.messages.size)
    }

    @Test
    fun a8_6_removedAndRevokedFilesAreRejectedAndSessionsAreIsolated() {
        val reader = AttachmentReader(ContentResolverAttachmentSource(rule.activity.contentResolver))

        val removedUri = TestAttachmentProvider.put("gone", "gone.txt", "abc")
        TestAttachmentProvider.remove("gone")
        assertEquals(ReadOutcome.Rejected(RejectReason.NotFound), runBlocking { reader.read(removedUri.toString()) })

        val revokedUri = TestAttachmentProvider.put("rev", "rev.txt", "abc")
        TestAttachmentProvider.revoke("rev")
        assertEquals(ReadOutcome.Rejected(RejectReason.PermissionDenied), runBlocking { reader.read(revokedUri.toString()) })

        val s1 = openNewConversation()
        readAndAttachToSession(s1, "s1doc", "s1.txt", "PRIVADO_SESSAO_1")
        val rev1 = currentSession()!!.draftRevision
        // Revisão antiga é descartada.
        assertEquals(
            DraftAttachOutcome.Stale,
            graph.sessions.addDraftAttachment(s1, rev1 - 1, Attachment("x", "x.txt", AttachmentKind.File, "x")),
        )

        // Nova sessão começa sem anexos e não envia nada da sessão 1.
        simulatedAgent().enqueue(FakeAgent.Script.success("[Simulado] Limpo.", chunks = 1, delayMs = 5))
        val s2 = graph.sessions.createSession(
            currentSession()!!.account,
            currentSession()!!.modelId,
            currentSession()!!.modelName,
        )!!
        assertTrue(graph.sessions.sessions.value.first { it.id == s2 }.draftAttachments.isEmpty())
        val beforeS2 = simulatedRequests()
        graph.sessions.send(s2, "mensagem na sessao 2")
        rule.waitUntil(timeoutMillis = 10_000) {
            simulatedRequests() == beforeS2 + 1 &&
                graph.sessions.sessions.value.first { it.id == s2 }.messages.lastOrNull()?.state == MessageState.Completed
        }
        val s2Sent = simulatedAgent().receivedRequests.last().history.last().text
        assertTrue(s2Sent.contains("mensagem na sessao 2"))
        assertFalse(s2Sent.contains("PRIVADO_SESSAO_1"))
    }

    @Test
    fun a8_2_fullScreenDocumentPickerOkCancelErrorAndRotation() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        openNewConversation()

        // 1. Cancelamento no seletor real preserva rascunho e não adiciona anexo.
        rule.onNode(hasSetTextAction()).performTextInput("rascunho antes")
        val cancelMonitor = instrumentation.addMonitor(
            openDocumentFilter(),
            Instrumentation.ActivityResult(Activity.RESULT_CANCELED, null),
            true,
        )
        try {
            rule.onNodeWithContentDescription(str(R.string.conversa_attach_cd)).performClick()
            rule.waitUntil(timeoutMillis = 5_000) { cancelMonitor.hits == 1 }
        } finally {
            instrumentation.removeMonitor(cancelMonitor)
        }
        rule.waitForIdle()
        assertTrue(currentSession()!!.draftAttachments.isEmpty())
        rule.onNode(hasText("rascunho antes")).assertIsDisplayed()

        // 2. Erro (arquivo removido) mostra aviso próprio.
        val missingUri = TestAttachmentProvider.put("pick-missing", "sumiu.txt", "abc")
        TestAttachmentProvider.remove("pick-missing")
        val errorMonitor = instrumentation.addMonitor(
            openDocumentFilter(),
            Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().setData(missingUri)),
            true,
        )
        try {
            rule.onNodeWithContentDescription(str(R.string.conversa_attach_cd)).performClick()
            rule.waitUntil(timeoutMillis = 5_000) { errorMonitor.hits == 1 }
        } finally {
            instrumentation.removeMonitor(errorMonitor)
        }
        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodes(hasText(str(R.string.attach_error_not_found))).fetchSemanticsNodes().isNotEmpty()
        }

        // 3. Sucesso + rotação da Activity: leitura no AppGraph sobrevive e exibe o chip.
        val okUri = TestAttachmentProvider.put("pick-ok", "seletor.txt", "conteudo_do_seletor")
        val okMonitor = instrumentation.addMonitor(
            openDocumentFilter(),
            Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().setData(okUri)),
            true,
        )
        try {
            rule.onNodeWithContentDescription(str(R.string.conversa_attach_cd)).performClick()
            rule.waitUntil(timeoutMillis = 5_000) { okMonitor.hits == 1 }
            rule.activityRule.scenario.onActivity {
                it.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE
            }
            rule.waitUntil(timeoutMillis = 5_000) {
                currentSession()?.draftAttachments?.any { it.name == "seletor.txt" } == true
            }
            rule.onNode(hasText("seletor.txt", substring = true)).assertIsDisplayed()
        } finally {
            instrumentation.removeMonitor(okMonitor)
            rule.activityRule.scenario.onActivity {
                it.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
            }
        }
    }

    @Test
    fun a8_3_previewShowsLineCountExpandsAndPreservesConflictMarkers() {
        val before = simulatedRequests()
        simulatedAgent().enqueue(FakeAgent.Script.success("[Simulado] Ok.", chunks = 1, delayMs = 5))
        val sessionId = openNewConversation()
        val lines = (1..25).joinToString("\n") { idx ->
            when (idx) {
                2 -> "<<<<<<< HEAD"
                3 -> "=======\n>>>>>>> branch"
                else -> "linha $idx do arquivo"
            }
        }
        readAndAttachToSession(sessionId, "conflito", "conflito.txt", lines)
        rule.onNode(hasSetTextAction()).performTextInput("confira")
        rule.onNode(hasText(str(R.string.conversa_send)) and hasClickAction()).clickWhenSettled()

        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodes(hasText(str(R.string.conversa_preview_title))).fetchSemanticsNodes().isNotEmpty()
        }
        rule.onNode(hasText(str(R.string.conversa_preview_lines_shown, 16, 26))).performScrollTo().assertIsDisplayed()
        rule.onNode(hasText(str(R.string.conversa_preview_expand)) and hasClickAction()).performScrollTo().performClick()
        rule.onNode(hasText("linha 25 do arquivo", substring = true)).performScrollTo().assertIsDisplayed()

        rule.onNode(hasText(str(R.string.conversa_preview_confirm)) and hasClickAction()).performClick()
        rule.waitUntil(timeoutMillis = 10_000) { lastAssistantState() == MessageState.Completed }
        assertEquals(before + 1, simulatedRequests())
        val sent = simulatedAgent().receivedRequests.last().history.last().text
        assertTrue(sent.contains("<<<<<<< HEAD"))
        assertTrue(sent.contains(">>>>>>> branch"))
    }

    @Test
    fun a8_5_failedSendOffersManualRetryWithSamePayloadAndAccount() {
        val before = simulatedRequests()
        simulatedAgent().enqueue(
            FakeAgent.Script(listOf(FakeAgent.Step.Emit(AgentEvent.Failed(AgentFailure.Offline)))),
            FakeAgent.Script.success("[Simulado] Recuperado", chunks = 1, delayMs = 5),
        )
        val sessionId = openNewConversation()
        readAndAttachToSession(sessionId, "doc-fail", "falha.txt", "DADOS_FALHA_OFFLINE")
        rule.onNode(hasSetTextAction()).performTextInput("tente")
        rule.onNode(hasText(str(R.string.conversa_send)) and hasClickAction()).clickWhenSettled()
        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodes(hasText(str(R.string.conversa_preview_confirm))).fetchSemanticsNodes().isNotEmpty()
        }
        rule.onNode(hasText(str(R.string.conversa_preview_confirm)) and hasClickAction()).performClick()

        rule.waitUntil(timeoutMillis = 10_000) {
            lastAssistantState() == MessageState.Failed(AgentFailure.Offline)
        }
        assertEquals(before + 1, simulatedRequests())
        rule.onNode(hasText(str(R.string.conversa_retry_failed)) and hasClickAction()).performClick()

        rule.waitUntil(timeoutMillis = 10_000) { lastAssistantState() == MessageState.Completed }
        assertEquals(before + 2, simulatedRequests())
        val req1 = simulatedAgent().receivedRequests[simulatedAgent().receivedRequests.size - 2]
        val req2 = simulatedAgent().receivedRequests.last()
        assertEquals(req1.account, req2.account)
        assertEquals(req1.history.last().text, req2.history.last().text)
        assertEquals(2, currentSession()!!.messages.size)
    }

    @Test
    fun a8_3_previewDetectsVisualOverflowForSingleLongParagraphAndAllowsExpand() {
        val sessionId = openNewConversation()
        val paragraph = "palavra ".repeat(235) + "FIM_PARAGRAFO_UNICO"
        assertTrue(paragraph.length in 1850..1999)
        assertEquals(1, paragraph.lines().size)
        readAndAttachToSession(sessionId, "paragrafo", "paragrafo.txt", paragraph)

        rule.onNode(hasSetTextAction()).performTextInput("confira")
        rule.onNode(hasText(str(R.string.conversa_send)) and hasClickAction()).clickWhenSettled()

        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodes(hasText(str(R.string.conversa_preview_title))).fetchSemanticsNodes().isNotEmpty()
        }
        assertTrue(
            rule.onAllNodes(hasText(str(R.string.conversa_preview_lines_shown, 1, 1))).fetchSemanticsNodes().isEmpty(),
        )
        rule.onNode(hasText(str(R.string.conversa_preview_expand)) and hasClickAction())
            .performScrollTo()
            .assertIsDisplayed()
            .performClick()
        rule.onNode(hasText("FIM_PARAGRAFO_UNICO", substring = true)).performScrollTo().assertIsDisplayed()
    }

    private fun openDocumentFilter(): IntentFilter = IntentFilter(Intent.ACTION_OPEN_DOCUMENT).apply {
        addCategory(Intent.CATEGORY_OPENABLE)
        addDataType("*/*")
    }
}
