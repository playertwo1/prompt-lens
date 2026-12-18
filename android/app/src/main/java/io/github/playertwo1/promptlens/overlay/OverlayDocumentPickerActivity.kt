package io.github.playertwo1.promptlens.overlay

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.lifecycle.lifecycleScope
import io.github.playertwo1.promptlens.PromptLensApp
import io.github.playertwo1.promptlens.agent.SessionStore.AttachmentFeedbackReason
import kotlinx.coroutines.launch

/**
 * Activity transparente e não exportada que só hospeda o seletor OpenDocument quando o usuário toca em
 * "Anexar" no balão. Usa taskAffinity vazia para não trazer o MainActivity à frente, oculta o balão
 * enquanto está aberta via [OverlayGate.setPickerVisible], e delega a leitura ao
 * [io.github.playertwo1.promptlens.agent.AttachmentImportCoordinator] do processo (sobrevive à rotação).
 */
class OverlayDocumentPickerActivity : ComponentActivity() {
    private val graph get() = (application as PromptLensApp).graph

    private var sessionId: String? = null
    private var expectedRevision: Long = -1L
    private var deleteIfEmptyOnCancel: Boolean = false
    private var inFlightImportId: String? = null

    private val picker = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        val targetSessionId = sessionId
        val targetRevision = expectedRevision
        if (uri == null || targetSessionId == null || targetRevision < 0L) {
            if (deleteIfEmptyOnCancel && targetSessionId != null) {
                graph.sessions.deleteSessionIfEmpty(targetSessionId)
            }
            finishPicker()
            return@registerForActivityResult
        }
        OverlayGate.markPickerImportStarted(taskId)
        val importId = graph.attachmentImporter.importFromUri(
            sessionId = targetSessionId,
            expectedRevision = targetRevision,
            uriString = uri.toString(),
            deleteEmptySessionOnReject = deleteIfEmptyOnCancel,
        )
        inFlightImportId = importId
        awaitImportAndFinish(importId)
    }

    private fun finishPicker() {
        OverlayGate.setPickerVisible(false)
        finish()
    }

    private fun awaitImportAndFinish(importId: String) {
        lifecycleScope.launch {
            graph.attachmentImporter.awaitImport(importId)
            finishPicker()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        sessionId = intent?.getStringExtra(EXTRA_SESSION_ID)?.takeIf { it.isNotBlank() }
        expectedRevision = intent?.getLongExtra(EXTRA_DRAFT_REVISION, -1L) ?: -1L
        deleteIfEmptyOnCancel = intent?.getBooleanExtra(EXTRA_DELETE_IF_EMPTY, false) ?: false
        inFlightImportId = savedInstanceState?.getString(KEY_IMPORT_ID)
        val targetSessionId = sessionId
        if (targetSessionId == null || expectedRevision < 0L) {
            finish()
            return
        }
        OverlayGate.markPickerOpened(taskId, targetSessionId, deleteIfEmptyOnCancel)
        val pendingImport = inFlightImportId
        if (pendingImport != null) {
            awaitImportAndFinish(pendingImport)
        } else if (savedInstanceState == null) {
            try {
                picker.launch(ATTACHABLE_TYPES)
            } catch (missing: ActivityNotFoundException) {
                graph.sessions.reportAttachmentFeedback(
                    targetSessionId,
                    expectedRevision,
                    AttachmentFeedbackReason.PickerUnavailable,
                )
                if (deleteIfEmptyOnCancel) {
                    graph.sessions.deleteSessionIfEmpty(targetSessionId)
                }
                finishPicker()
            }
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        inFlightImportId?.let { outState.putString(KEY_IMPORT_ID, it) }
    }

    override fun onDestroy() {
        if (isFinishing) {
            val targetSessionId = sessionId
            if (deleteIfEmptyOnCancel && inFlightImportId == null && targetSessionId != null) {
                graph.sessions.deleteSessionIfEmpty(targetSessionId)
            }
            OverlayGate.setPickerVisible(false)
        }
        super.onDestroy()
    }

    companion object {
        private const val EXTRA_SESSION_ID = "promptlens.extra.SESSION_ID"
        private const val EXTRA_DRAFT_REVISION = "promptlens.extra.DRAFT_REVISION"
        private const val EXTRA_DELETE_IF_EMPTY = "promptlens.extra.DELETE_IF_EMPTY"
        private const val KEY_IMPORT_ID = "promptlens.state.IMPORT_ID"
        private val ATTACHABLE_TYPES = arrayOf("text/*", "application/json", "application/xml")

        fun intent(
            context: Context,
            sessionId: String,
            draftRevision: Long,
            deleteIfEmptyOnCancel: Boolean = false,
        ): Intent = Intent(context, OverlayDocumentPickerActivity::class.java)
            .putExtra(EXTRA_SESSION_ID, sessionId)
            .putExtra(EXTRA_DRAFT_REVISION, draftRevision)
            .putExtra(EXTRA_DELETE_IF_EMPTY, deleteIfEmptyOnCancel)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }
}
