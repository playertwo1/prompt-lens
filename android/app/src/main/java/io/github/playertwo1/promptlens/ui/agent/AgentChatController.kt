package io.github.playertwo1.promptlens.ui.agent

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.PrepareOutcome
import io.github.playertwo1.promptlens.agent.PreparedChatSend
import io.github.playertwo1.promptlens.agent.SendOutcome
import io.github.playertwo1.promptlens.agent.SessionStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/**
 * Shared send/preview/retry orchestration controller for [ConversaContent] and [OverlayAgentTab].
 * Keeps attachment preview preparation, direct send, preview confirmation, stale invalidation,
 * and retry notice handling in one place.
 */
@Stable
class AgentChatController(
    private val store: SessionStore,
    private val scope: CoroutineScope,
) {
    var notice by mutableIntStateOf(0)
        private set

    var preparing by mutableStateOf(false)
        private set

    var pendingPreview by mutableStateOf<PreparedChatSend?>(null)
        private set

    private var confirming: Job? = null

    fun showNotice(resId: Int) {
        notice = resId
    }

    fun clearNotice() {
        notice = 0
    }

    fun dismissPreview() {
        confirming?.cancel()
        pendingPreview = null
    }

    fun invalidatePreviewIfStale(session: ChatSession?, draft: String) {
        val current = pendingPreview ?: return
        if (isPreparedSendStale(current, session, draft)) {
            pendingPreview = null
        }
    }

    fun submit(
        session: ChatSession,
        draft: String,
        onDraftCleared: () -> Unit,
    ) {
        if (preparing || !session.loaded) return
        if (session.draftAttachments.isEmpty()) {
            when (val outcome = store.send(session.id, draft)) {
                is SendOutcome.Started -> {
                    onDraftCleared()
                    notice = 0
                }
                else -> {
                    val failureNotice = directSendFailureNotice(outcome)
                    if (failureNotice != 0) notice = failureNotice
                }
            }
            return
        }
        preparing = true
        scope.launch {
            try {
                when (val prepared = store.prepareSend(session.id, draft)) {
                    is PrepareOutcome.Ready -> {
                        pendingPreview = prepared.prepared
                        notice = 0
                    }
                    else -> {
                        val failureNotice = prepareFailureNotice(prepared)
                        if (failureNotice != 0) notice = failureNotice
                    }
                }
            } finally {
                preparing = false
            }
        }
    }

    fun confirmPreview(onDraftCleared: () -> Unit) {
        val preview = pendingPreview ?: return
        if (confirming?.isActive == true) return
        confirming = scope.launch {
            val outcome = store.confirmPreparedSend(preview)
            pendingPreview = null
            if (outcome is SendOutcome.Started) onDraftCleared()
            notice = if (outcome is SendOutcome.Started) 0 else sendFailureNotice(outcome)
        }
    }

    fun retry(sessionId: String) {
        val outcome = store.resend(sessionId)
        if (outcome !is SendOutcome.Started) {
            notice = sendFailureNotice(outcome)
        }
    }
}

@Composable
fun rememberAgentChatController(
    store: SessionStore,
    sessionKey: String?,
): AgentChatController {
    val scope = rememberCoroutineScope()
    return remember(store, sessionKey) {
        AgentChatController(store = store, scope = scope)
    }
}
