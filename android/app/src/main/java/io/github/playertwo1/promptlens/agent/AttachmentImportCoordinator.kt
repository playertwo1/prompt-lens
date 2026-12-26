package io.github.playertwo1.promptlens.agent

import io.github.playertwo1.promptlens.agent.SessionStore.AttachmentFeedbackReason
import io.github.playertwo1.promptlens.editor.Attachment
import io.github.playertwo1.promptlens.editor.AttachmentKind
import io.github.playertwo1.promptlens.editor.AttachmentReader
import io.github.playertwo1.promptlens.editor.ReadOutcome
import io.github.playertwo1.promptlens.editor.RejectReason
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/**
 * Único dono da leitura assíncrona de documentos para rascunho de conversa (tela cheia e balão).
 * Roda no escopo do processo ([AppGraph]) usando o ContentResolver da aplicação, sem reter Activity:
 * rotação ou recriação de tela não cancela a leitura nem perde o resultado.
 *
 * Permissão temporária da URI: o seletor (ACTION_OPEN_DOCUMENT) concede FLAG_GRANT_READ_URI_PERMISSION
 * ao pacote/UID do processo chamador; portanto, o ContentResolver da aplicação mantém acesso de
 * leitura durante toda a execução desta corrotina, mesmo se a Activity for recriada por rotação.
 */
class AttachmentImportCoordinator(
    private val scope: CoroutineScope,
    private val reader: AttachmentReader,
    private val store: SessionStore,
    private val newId: () -> String = { UUID.randomUUID().toString() },
) {
    private val inFlight = ConcurrentHashMap<String, Job>()

    /**
     * Inicia a leitura de [uriString] e vincula o resultado a [sessionId] e [expectedRevision].
     * Retorna um id de importação para que uma Activity hospedeira possa aguardar a conclusão sem
     * cancelar o trabalho ao rotacionar.
     */
    fun importFromUri(
        sessionId: String,
        expectedRevision: Long,
        uriString: String,
        deleteEmptySessionOnReject: Boolean = false,
    ): String {
        val importId = newId()
        val job = scope.launch(start = CoroutineStart.LAZY) {
            try {
                when (val outcome = reader.read(uriString)) {
                    is ReadOutcome.Ok -> {
                        val attachOutcome = store.addDraftAttachment(
                            sessionId = sessionId,
                            expectedRevision = expectedRevision,
                            attachment = Attachment(
                                id = newId(),
                                name = outcome.name,
                                kind = AttachmentKind.File,
                                text = outcome.text,
                            ),
                        )
                        when (attachOutcome) {
                            DraftAttachOutcome.TotalTooLarge -> {
                                store.reportAttachmentFeedback(sessionId, expectedRevision, AttachmentFeedbackReason.TotalTooLarge)
                                if (deleteEmptySessionOnReject) store.deleteSessionIfEmpty(sessionId)
                            }
                            DraftAttachOutcome.TooManyChars -> {
                                store.reportAttachmentFeedback(sessionId, expectedRevision, AttachmentFeedbackReason.TooManyChars)
                                if (deleteEmptySessionOnReject) store.deleteSessionIfEmpty(sessionId)
                            }
                            DraftAttachOutcome.Stale -> {
                                if (deleteEmptySessionOnReject) store.deleteSessionIfEmpty(sessionId)
                            }
                            DraftAttachOutcome.Added, DraftAttachOutcome.Duplicate,
                            DraftAttachOutcome.SessionMissing,
                            -> Unit
                        }
                    }
                    is ReadOutcome.Rejected -> {
                        store.reportAttachmentFeedback(
                            sessionId = sessionId,
                            expectedRevision = expectedRevision,
                            reason = outcome.reason.toFeedbackReason(),
                        )
                        if (deleteEmptySessionOnReject) {
                            store.deleteSessionIfEmpty(sessionId)
                        }
                    }
                }
            } finally {
                inFlight.remove(importId)
            }
        }
        inFlight[importId] = job
        job.start()
        return importId
    }

    suspend fun awaitImport(importId: String) {
        inFlight[importId]?.join()
    }
}

private fun RejectReason.toFeedbackReason(): AttachmentFeedbackReason = when (this) {
    RejectReason.UnsupportedUri -> AttachmentFeedbackReason.UnsupportedUri
    RejectReason.OwnContent -> AttachmentFeedbackReason.OwnContent
    RejectReason.TooLarge -> AttachmentFeedbackReason.TooLarge
    RejectReason.Binary -> AttachmentFeedbackReason.Binary
    RejectReason.PermissionDenied -> AttachmentFeedbackReason.PermissionDenied
    RejectReason.NotFound -> AttachmentFeedbackReason.NotFound
    RejectReason.ReadFailed -> AttachmentFeedbackReason.ReadFailed
}
