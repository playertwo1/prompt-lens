package io.github.playertwo1.promptlens.ui.agent

import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.ChatMessage
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.agent.PrepareOutcome
import io.github.playertwo1.promptlens.agent.PreparedChatSend
import io.github.playertwo1.promptlens.agent.SendOutcome
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AgentChatControllerTest {

    private val accountA = AccountRef(providerId = "codex", accountId = "acc-1")
    private val accountB = AccountRef(providerId = "codex", accountId = "acc-2")

    @Test
    fun `prepareFailureNotice maps all prepare outcomes`() {
        assertEquals(R.string.conversa_empty_send, prepareFailureNotice(PrepareOutcome.EmptyText))
        assertEquals(R.string.conversa_too_large, prepareFailureNotice(PrepareOutcome.TooLarge))
        assertEquals(R.string.conversa_account_unavailable, prepareFailureNotice(PrepareOutcome.AccountUnavailable))
        assertEquals(R.string.send_dialog_redaction, prepareFailureNotice(PrepareOutcome.RedactionFailed))
        assertEquals(R.string.conversa_preview_stale, prepareFailureNotice(PrepareOutcome.Stale))
        assertEquals(R.string.conversa_attach_unsupported, prepareFailureNotice(PrepareOutcome.AttachNotSupported))
        assertEquals(0, prepareFailureNotice(PrepareOutcome.Busy))
        assertEquals(0, prepareFailureNotice(PrepareOutcome.SessionMissing))
    }

    @Test
    fun `directSendFailureNotice maps all send outcomes`() {
        assertEquals(R.string.conversa_empty_send, directSendFailureNotice(SendOutcome.EmptyText))
        assertEquals(R.string.conversa_too_large, directSendFailureNotice(SendOutcome.TooLarge))
        assertEquals(R.string.conversa_account_unavailable, directSendFailureNotice(SendOutcome.AccountUnavailable))
        assertEquals(R.string.send_dialog_redaction, directSendFailureNotice(SendOutcome.RedactionFailed))
        assertEquals(R.string.conversa_attach_unsupported, directSendFailureNotice(SendOutcome.AttachNotSupported))
        assertEquals(0, directSendFailureNotice(SendOutcome.Started("req-1")))
        assertEquals(0, directSendFailureNotice(SendOutcome.Busy))
        assertEquals(0, directSendFailureNotice(SendOutcome.SessionMissing))
        assertEquals(0, directSendFailureNotice(SendOutcome.NothingToResend))
        assertEquals(0, directSendFailureNotice(SendOutcome.PreviewInvalidated))
        assertEquals(0, directSendFailureNotice(SendOutcome.AttachmentsNeedReattach))
    }

    @Test
    fun `isPreparedSendStale detects session, draftRevision, rawText, account, and model mismatches`() {
        val session = ChatSession(
            id = "s1",
            title = "Test",
            account = accountA,
            accountName = "Acc A",
            modelId = "gpt-5",
            modelName = "GPT-5",
            messages = emptyList(),
            revision = 1L,
            activeRequestId = null,
            updatedAt = 0L,
            draftRevision = 3L,
        )
        val prepared = PreparedChatSend(
            sessionId = "s1",
            account = accountA,
            accountName = "Acc A",
            modelId = "gpt-5",
            modelName = "GPT-5",
            draftRevision = 3L,
            rawText = "hello",
            maskedUserText = "hello",
            attachments = emptyList(),
            finalUserPayload = "hello",
            sensitive = false,
        )

        assertFalse(isPreparedSendStale(prepared, session, "  hello  "))
        assertTrue(isPreparedSendStale(prepared, null, "hello"))
        assertTrue(isPreparedSendStale(prepared, session.copy(draftRevision = 4L), "hello"))
        assertTrue(isPreparedSendStale(prepared, session, "changed"))
        assertTrue(isPreparedSendStale(prepared, session.copy(account = accountB), "hello"))
        assertTrue(isPreparedSendStale(prepared, session.copy(modelId = "gpt-5-mini"), "hello"))
    }

    @Test
    fun `canRetryMessage allows retry only for last failed or uncertain message when idle`() {
        val olderFailed = ChatMessage(
            id = "m1",
            role = AgentRole.Assistant,
            text = "",
            state = MessageState.Failed(AgentFailure.Offline),
            requestId = "req-0",
        )
        val lastFailed = ChatMessage(
            id = "m2",
            role = AgentRole.Assistant,
            text = "",
            state = MessageState.Failed(AgentFailure.Offline),
            requestId = "req-1",
        )
        val lastUncertain = lastFailed.copy(state = MessageState.Uncertain)
        val lastCompleted = lastFailed.copy(state = MessageState.Completed)

        val baseSession = ChatSession(
            id = "s1",
            title = "Test",
            account = accountA,
            accountName = "Acc A",
            modelId = "gpt-5",
            modelName = "GPT-5",
            messages = listOf(olderFailed, lastFailed),
            revision = 1L,
            activeRequestId = null,
            updatedAt = 0L,
        )

        assertFalse(canRetryMessage(baseSession, olderFailed))
        assertTrue(canRetryMessage(baseSession, lastFailed))
        assertFalse(canRetryMessage(baseSession.copy(activeRequestId = "req-1"), lastFailed))
        assertTrue(canRetryMessage(baseSession.copy(messages = listOf(olderFailed, lastUncertain)), lastUncertain))
        assertFalse(canRetryMessage(baseSession.copy(messages = listOf(olderFailed, lastCompleted)), lastCompleted))
    }
}
