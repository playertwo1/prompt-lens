package io.github.playertwo1.promptlens.editor

import io.github.playertwo1.promptlens.core.ScopeMode
import io.github.playertwo1.promptlens.sources.SourceAttachmentId
import io.github.playertwo1.promptlens.sources.SourceCheck
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.LocalDateTime

@OptIn(ExperimentalCoroutinesApi::class)
class EditorSessionTest {

    /** Melhorador controlado pelo teste: cada chamada espera [gate] antes de responder. */
    private class ScriptedImprover(
        override val source: ResultSource = ResultSource.Synthetic,
    ) : PromptImprover {
        val calls = mutableListOf<PreparedPayload>()
        val freshReaderCalls = mutableListOf<String>()
        var gate = CompletableDeferred<Unit>()
        var failure: Throwable? = null
        var freshReaderGate: CompletableDeferred<Unit>? = null
        var freshReaderResponse: String = "resposta do leitor novo"
        var freshReaderFailure: Throwable? = null

        override suspend fun improve(payload: PreparedPayload): ImprovedText {
            calls += payload
            gate.await()
            failure?.let { throw it }
            return ImprovedText("resultado para: ${payload.request}", source)
        }

        override suspend fun runFreshReader(candidate: String): String {
            freshReaderCalls += candidate
            freshReaderGate?.await()
            freshReaderFailure?.let { throw it }
            return freshReaderResponse
        }
    }

    private val fakeToken = "ghp_" + "SinteticoParaTeste" + "0123456789ABCDEF"

    private fun TestScope.session(
        improver: PromptImprover,
        builder: PayloadBuilder? = null,
        now: LocalDateTime = LocalDateTime.of(2026, 12, 16, 10, 0),
    ): EditorSession {
        var n = 0
        return EditorSession(
            scope = this,
            improver = improver,
            newId = { "id-${++n}" },
            payloadDispatcher = StandardTestDispatcher(testScheduler),
            payloadBuilder = builder ?: PayloadBuilder(variables = { phoneVariables(now) }),
            clock = { now },
        )
    }

    private fun attachment(id: String, text: String) = Attachment(id, "$id.kt", AttachmentKind.File, text)

    @Test
    fun improveCompletesWithResultForCurrentRevision() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("corrigir busca")
        session.improve()
        assertTrue(session.state.value.operation is ImproveState.Running)

        improver.gate.complete(Unit)
        advanceUntilIdle()

        val done = session.state.value.operation as ImproveState.Done
        assertEquals("resultado para: corrigir busca", done.result.text)
        assertEquals(session.state.value.draft.revision, done.result.revision)
        assertEquals(ResultSource.Synthetic, done.result.source)
        assertFalse(done.result.sensitive)
        assertEquals(1, improver.calls.size)
    }

    @Test
    fun successfulImproveChecksFidelity() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("corrigir src/busca.kt")
        session.improve()
        improver.gate.complete(Unit)
        advanceUntilIdle()

        val done = session.state.value.operation as ImproveState.Done
        // O resultado roteirizado repete o pedido: conferiu e não achou nada.
        assertTrue(done.result.fidelity!!.missing.isEmpty())
    }

    @Test
    fun improverReceivesPayloadNotRawDraft() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("usar o token $fakeToken aqui")
        session.improve()
        improver.gate.complete(Unit)
        advanceUntilIdle()

        val payload = improver.calls.single()
        assertFalse(payload.user.contains(fakeToken))
        assertFalse(payload.system.contains(fakeToken))
        val done = session.state.value.operation as ImproveState.Done
        assertTrue(done.result.sensitive)
        assertFalse(done.result.text.contains(fakeToken))
    }

    @Test
    fun doubleTapStartsOnlyOneOperation() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("texto")
        session.improve()
        session.improve()
        improver.gate.complete(Unit)
        advanceUntilIdle()
        assertEquals(1, improver.calls.size)
    }

    @Test
    fun lateResponseForOldRevisionIsDiscarded() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("v1")
        session.improve()
        session.updateText("v2")
        improver.gate.complete(Unit)
        advanceUntilIdle()

        assertEquals(ImproveState.Idle, session.state.value.operation)
        assertEquals(EditorNotice.StaleResultDiscarded, session.state.value.notice)
        assertEquals("v2", session.state.value.draft.text)
    }

    @Test
    fun cancelPreservesTextAndIgnoresLateAnswer() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("manter este texto")
        session.improve()
        session.cancel()
        assertEquals(ImproveState.Idle, session.state.value.operation)

        improver.gate.complete(Unit)
        advanceUntilIdle()

        assertEquals(ImproveState.Idle, session.state.value.operation)
        assertEquals("manter este texto", session.state.value.draft.text)
    }

    @Test
    fun editingDuringRunKeepsOperationRunning() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("a")
        session.improve()
        session.updateText("ab")

        assertTrue(session.state.value.operation is ImproveState.Running)
        assertEquals("ab", session.state.value.draft.text)
        improver.gate.complete(Unit)
        advanceUntilIdle()
    }

    @Test
    fun undoRestoresTextBeforeAcceptance() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("original")
        session.improve()
        improver.gate.complete(Unit)
        advanceUntilIdle()

        session.acceptResult()
        assertEquals("resultado para: original", session.state.value.draft.text)

        session.undo()
        assertEquals("original", session.state.value.draft.text)
        assertNull(session.state.value.undo)
    }

    @Test
    fun undoIsIgnoredAfterUserEditsAcceptedText() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("original")
        session.improve()
        improver.gate.complete(Unit)
        advanceUntilIdle()
        session.acceptResult()
        session.updateText("editado depois")

        session.undo()
        assertEquals("editado depois", session.state.value.draft.text)
        assertNull(session.state.value.undo)
    }

    @Test
    fun editingResultKeepsOriginalDraft() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("original")
        session.improve()
        improver.gate.complete(Unit)
        advanceUntilIdle()

        session.editResult("minha versão")
        assertEquals("original", session.state.value.draft.text)
        session.acceptResult()
        assertEquals("minha versão", session.state.value.draft.text)
    }

    @Test
    fun dismissResultKeepsDraft() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("original")
        session.improve()
        improver.gate.complete(Unit)
        advanceUntilIdle()

        session.dismissResult()
        assertEquals(ImproveState.Idle, session.state.value.operation)
        assertEquals("original", session.state.value.draft.text)
    }

    @Test
    fun removingAttachmentChangesRevision() = runTest {
        val session = session(ScriptedImprover())
        val attachment = attachment("a1", "fun busca() {}")
        assertEquals(AttachOutcome.Added, session.addAttachment(attachment))
        val before = session.state.value.draft.revision
        session.removeAttachment("a1")
        assertTrue(session.state.value.draft.revision > before)
        assertTrue(session.state.value.draft.attachments.isEmpty())
    }

    @Test
    fun removingMissingAttachmentDoesNotChangeRevision() = runTest {
        val session = session(ScriptedImprover())
        val before = session.state.value.draft.revision
        session.removeAttachment("nao-existe")
        assertEquals(before, session.state.value.draft.revision)
    }

    @Test
    fun duplicateAttachmentIsIgnored() = runTest {
        val session = session(ScriptedImprover())
        session.addAttachment(attachment("a1", "x"))
        assertEquals(AttachOutcome.Duplicate, session.addAttachment(attachment("a1", "x")))
        assertEquals(1, session.state.value.draft.attachments.size)
    }

    @Test
    fun totalAttachmentLimitIsEnforced() = runTest {
        val session = session(ScriptedImprover())
        val threeMiB = "a".repeat(3 * 1024 * 1024)
        assertEquals(AttachOutcome.Added, session.addAttachment(attachment("one", threeMiB)))
        assertEquals(AttachOutcome.TotalTooLarge, session.addAttachment(attachment("two", "b".repeat(2 * 1024 * 1024))))
        assertEquals(1, session.state.value.draft.attachments.size)
    }

    @Test
    fun unchangedValuesDoNotBumpRevision() = runTest {
        val session = session(ScriptedImprover())
        session.updateText("igual")
        val rev = session.state.value.draft.revision
        session.updateText("igual")
        session.setMode(EditorMode.Auto)
        session.setLevel(DEFAULT_CONTEXT_LEVEL)
        assertEquals(rev, session.state.value.draft.revision)
    }

    @Test
    fun levelIsClampedBetweenOneAndFive() = runTest {
        val session = session(ScriptedImprover())
        session.setLevel(9)
        assertEquals(5, session.state.value.draft.level)
        session.setLevel(0)
        assertEquals(1, session.state.value.draft.level)
    }

    @Test
    fun structureSelectionReachesPayload() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("criar login")
        session.setStructure("brief")
        assertEquals("brief", session.state.value.draft.structureId)
        session.improve()
        improver.gate.complete(Unit)
        advanceUntilIdle()
        assertTrue(improver.calls.single().system.contains("Acceptance criteria"))
    }

    @Test
    fun missingProviderFailsWithoutErasingDraft() = runTest {
        val improver = ScriptedImprover()
        improver.failure = NoProviderException()
        improver.gate.complete(Unit)
        val session = session(improver)
        session.updateText("texto")
        session.improve()
        advanceUntilIdle()

        assertEquals(ImproveState.Failed(FailureReason.NoProvider), session.state.value.operation)
        assertEquals("texto", session.state.value.draft.text)
    }

    @Test
    fun unexpectedErrorFailsAsUnexpected() = runTest {
        val improver = ScriptedImprover()
        improver.failure = IllegalStateException("falha sintética")
        improver.gate.complete(Unit)
        val session = session(improver)
        session.updateText("texto")
        session.improve()
        advanceUntilIdle()

        assertEquals(ImproveState.Failed(FailureReason.Unexpected), session.state.value.operation)
    }

    @Test
    fun redactionFailureBlocksImproverCall() = runTest {
        val failing = object : Redactor {
            override fun text(text: String) = throw IllegalStateException("falha sintética")
            override fun attachment(name: String, text: String) = throw IllegalStateException("falha sintética")
        }
        val improver = ScriptedImprover()
        val session = session(improver, builder = PayloadBuilder(failing))
        session.updateText("texto qualquer")
        session.improve()
        advanceUntilIdle()

        assertEquals(ImproveState.Failed(FailureReason.RedactionFailed), session.state.value.operation)
        assertTrue(improver.calls.isEmpty())
        assertEquals("texto qualquer", session.state.value.draft.text)
    }

    @Test
    fun unresolvedVariableBlocksImproveAndKeepsIdle() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("analise {{branch}} agora")
        session.improve()
        advanceUntilIdle()
        assertEquals(ImproveState.Idle, session.state.value.operation)
        assertTrue(improver.calls.isEmpty())
    }

    @Test
    fun phoneDateVariableIsResolvedBeforeImprove() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("revisão de {{date}}")
        session.improve()
        improver.gate.complete(Unit)
        advanceUntilIdle()
        assertEquals("revisão de 2026-12-16", improver.calls.single().request)
    }

    @Test
    fun blankDraftDoesNotStartOperation() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("   ")
        session.improve()
        advanceUntilIdle()
        assertEquals(ImproveState.Idle, session.state.value.operation)
        assertTrue(improver.calls.isEmpty())
    }

    @Test
    fun sharedTextFillsEmptyDraftWithoutCallingImprover() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        assertEquals(ShareOutcome.Filled, session.offerSharedText("corrija a busca"))
        advanceUntilIdle()
        assertEquals("corrija a busca", session.state.value.draft.text)
        assertNull(session.state.value.received)
        assertEquals(ImproveState.Idle, session.state.value.operation)
        assertTrue(improver.calls.isEmpty())
    }

    @Test
    fun sharedTextWithDraftAwaitsChoiceAndNeverImproves() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("rascunho atual")
        assertEquals(ShareOutcome.AwaitingChoice, session.offerSharedText("texto recebido"))
        advanceUntilIdle()

        assertEquals("texto recebido", session.state.value.received?.text)
        assertEquals("rascunho atual", session.state.value.draft.text)
        assertTrue(improver.calls.isEmpty())
    }

    @Test
    fun sharedTextAppendAndReplaceAndCancel() = runTest {
        val session = session(ScriptedImprover())
        session.updateText("atual")
        session.offerSharedText("novo")
        session.resolveReceived(ReceivedChoice.Append)
        assertEquals("atual\n\nnovo", session.state.value.draft.text)
        assertNull(session.state.value.received)

        session.offerSharedText("outro")
        session.resolveReceived(ReceivedChoice.Cancel)
        assertEquals("atual\n\nnovo", session.state.value.draft.text)
        assertNull(session.state.value.received)

        session.offerSharedText("substituto")
        session.resolveReceived(ReceivedChoice.Replace)
        assertEquals("substituto", session.state.value.draft.text)
    }

    @Test
    fun blankAndOversizedSharedTextAreRefused() = runTest {
        val session = session(ScriptedImprover())
        assertEquals(ShareOutcome.Empty, session.offerSharedText("  "))
        val tooLarge = "a".repeat(MAX_SHARED_TEXT_BYTES + 1)
        assertEquals(ShareOutcome.TooLarge, session.offerSharedText(tooLarge))
        assertEquals("", session.state.value.draft.text)
    }

    @Test
    fun insertTextAppendsWithoutImproving() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("base")
        session.insertText("prompt rápido")
        advanceUntilIdle()
        assertEquals("base\n\nprompt rápido", session.state.value.draft.text)
        assertTrue(improver.calls.isEmpty())
    }

    @Test
    fun restoreOnlyAppliesToPristineSession() = runTest {
        val session = session(ScriptedImprover())
        session.restore(DraftSnapshot("salvo", EditorMode.BugFix, 4, null, emptyList(), "steps"))
        assertEquals("salvo", session.state.value.draft.text)
        assertEquals("steps", session.state.value.draft.structureId)
        assertEquals(4, session.state.value.draft.level)

        session.restore(DraftSnapshot("outro", EditorMode.Auto, 1, null, emptyList()))
        assertEquals("salvo", session.state.value.draft.text)
    }

    @Test
    fun sourceFlowPropagatesReactiveUpdatesFromImprover() = runTest(UnconfinedTestDispatcher()) {
        val backing = MutableStateFlow<ResultSource>(ResultSource.Provider(""))
        val improver = object : PromptImprover {
            override val source: ResultSource get() = backing.value
            override val sourceFlow: Flow<ResultSource> = backing
            override suspend fun improve(payload: PreparedPayload): ImprovedText = ImprovedText("ok", backing.value)
        }
        val session = EditorSession(
            scope = backgroundScope,
            improver = improver,
            payloadDispatcher = StandardTestDispatcher(testScheduler),
        )
        val observed = mutableListOf<ResultSource>()
        val job = backgroundScope.launch(UnconfinedTestDispatcher(testScheduler)) {
            session.sourceFlow.collect { observed += it }
        }

        assertEquals(ResultSource.Provider(""), observed.last())
        backing.value = ResultSource.Provider("Codex")
        assertEquals(ResultSource.Provider("Codex"), observed.last())
        backing.value = ResultSource.Synthetic
        assertEquals(ResultSource.Synthetic, observed.last())

        job.cancel()
    }

    @Test
    fun droppingASourceInterruptsTheImproveThatUsesIt() = runTest {
        val improver = ScriptedImprover()
        val session = EditorSession(
            scope = this,
            improver = improver,
            payloadDispatcher = StandardTestDispatcher(testScheduler),
            sourceGate = { SourceCheck.Ok },
        )
        session.updateText("resuma")
        session.addAttachment(attachment(SourceAttachmentId("f1", false, "n").encode(), "sigilo"))
        session.improve()
        session.dropSources(setOf("f1"))
        advanceUntilIdle()
        assertEquals(ImproveState.Failed(FailureReason.SourceBlocked), session.state.value.operation)
        assertTrue(improver.calls.isEmpty())
    }

    @Test
    fun blockedSourceStopsImproveAndExplainsWhy() = runTest {
        val improver = ScriptedImprover()
        lateinit var session: EditorSession
        session = EditorSession(
            scope = this,
            improver = improver,
            payloadDispatcher = StandardTestDispatcher(testScheduler),
            sourceGate = {
                session.dropSources(setOf("f1"))
                SourceCheck.Blocked
            },
        )
        session.updateText("resuma")
        session.addAttachment(attachment(SourceAttachmentId("f1", false, "n").encode(), "sigilo"))
        session.addAttachment(attachment("comum", "livre"))
        session.improve()
        advanceUntilIdle()
        assertEquals(ImproveState.Failed(FailureReason.SourceBlocked), session.state.value.operation)
        assertEquals(listOf("comum"), session.state.value.draft.attachments.map { it.id })
        assertTrue(improver.calls.isEmpty())
    }

    @Test
    fun refineUsesEditedResultPreservesSensitiveAndRecomputesFidelity() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("corrigir src/busca.kt com $fakeToken")
        session.improve()
        improver.gate.complete(Unit)
        advanceUntilIdle()

        val initial = (session.state.value.operation as ImproveState.Done).result
        session.editResult("versão editada manualmente")
        improver.gate = CompletableDeferred()
        session.refine("inclua src/busca.kt")

        val running = session.state.value.operation as ImproveState.Running
        assertEquals(initial, running.previousResult)

        improver.gate.complete(Unit)
        advanceUntilIdle()

        assertEquals(2, improver.calls.size)
        val secondPayload = improver.calls[1]
        assertTrue(secondPayload.user.contains("versão editada manualmente"))
        assertTrue(secondPayload.user.contains("inclua src/busca.kt"))

        val done = session.state.value.operation as ImproveState.Done
        assertTrue(done.result.sensitive)
        assertNull(session.state.value.resultEdit)
        assertTrue(done.result.fidelity!!.missing.isEmpty())
    }

    @Test
    fun cancelDuringRefineRestoresPreviousResult() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("corrigir busca")
        session.improve()
        improver.gate.complete(Unit)
        advanceUntilIdle()

        val initial = (session.state.value.operation as ImproveState.Done).result
        improver.gate = CompletableDeferred()
        session.refine("mais direto")
        assertTrue(session.state.value.operation is ImproveState.Running)

        session.cancel()
        val restored = session.state.value.operation as ImproveState.Done
        assertEquals(initial, restored.result)

        improver.gate.complete(Unit)
        advanceUntilIdle()
        assertEquals(initial, (session.state.value.operation as ImproveState.Done).result)
    }

    @Test
    fun refineEnforcesSourceGateAndBlankGuard() = runTest {
        var allowSources = true
        val improver = ScriptedImprover()
        val session = EditorSession(
            scope = this,
            improver = improver,
            payloadDispatcher = StandardTestDispatcher(testScheduler),
            sourceGate = { if (allowSources) SourceCheck.Ok else SourceCheck.Blocked },
        )
        session.updateText("resuma")
        session.addAttachment(attachment(SourceAttachmentId("f1", false, "n").encode(), "conteudo"))
        session.improve()
        improver.gate.complete(Unit)
        advanceUntilIdle()

        session.refine("   ")
        assertEquals(1, improver.calls.size)

        allowSources = false
        improver.gate = CompletableDeferred()
        session.refine("mais curto")
        advanceUntilIdle()

        assertEquals(ImproveState.Failed(FailureReason.SourceBlocked), session.state.value.operation)
        assertEquals(1, improver.calls.size)
    }

    @Test
    fun editResultRecomputesFidelityLocallyAfterDebounce() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("corrigir src/busca.kt")
        session.improve()
        improver.gate.complete(Unit)
        advanceUntilIdle()

        val initial = (session.state.value.operation as ImproveState.Done).result
        assertTrue(initial.fidelity!!.missing.isEmpty())

        // Removing the path from the edited result should surface a missing finding after debounce.
        session.editResult("corrigir a tela sem mencionar o arquivo")
        advanceUntilIdle()
        val afterRemove = (session.state.value.operation as ImproveState.Done).result
        assertTrue(afterRemove.fidelity!!.missing.any { it.text == "src/busca.kt" })

        // Restoring the path in the manual edit clears the missing finding.
        session.editResult("corrigir src/busca.kt com calma")
        advanceUntilIdle()
        val afterRestore = (session.state.value.operation as ImproveState.Done).result
        assertTrue(afterRestore.fidelity!!.missing.isEmpty())
        assertEquals(1, improver.calls.size)
    }

    @Test
    fun cancelFreshReaderStopsInFlightCallAndLeavesResultUntouched() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("corrigir busca")
        session.improve()
        improver.gate.complete(Unit)
        advanceUntilIdle()

        val initial = (session.state.value.operation as ImproveState.Done).result
        val gate = CompletableDeferred<Unit>()
        improver.freshReaderGate = gate

        session.runFreshReader()
        assertTrue(session.state.value.freshReader.busy)

        session.cancelFreshReader()
        assertEquals(FreshReaderState(), session.state.value.freshReader)
        assertEquals(initial, (session.state.value.operation as ImproveState.Done).result)

        gate.complete(Unit)
        advanceUntilIdle()
        assertEquals(FreshReaderState(), session.state.value.freshReader)
        assertEquals(initial, (session.state.value.operation as ImproveState.Done).result)
    }

    @Test
    fun dismissFreshReaderClearsOutputWithoutModifyingResult() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("corrigir busca")
        session.improve()
        improver.gate.complete(Unit)
        advanceUntilIdle()

        val initial = (session.state.value.operation as ImproveState.Done).result
        improver.freshReaderResponse = "  leitura limpa  "
        session.runFreshReader()
        advanceUntilIdle()

        assertEquals("leitura limpa", session.state.value.freshReader.output)
        assertEquals(listOf(initial.text), improver.freshReaderCalls)

        session.dismissFreshReader()
        assertEquals(FreshReaderState(), session.state.value.freshReader)
        assertEquals(initial, (session.state.value.operation as ImproveState.Done).result)
    }

    @Test
    fun freshReaderMapsEmptyAndTypedErrors() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("corrigir busca")
        session.improve()
        improver.gate.complete(Unit)
        advanceUntilIdle()

        improver.freshReaderResponse = "   "
        session.runFreshReader()
        advanceUntilIdle()
        assertEquals(FreshReaderError.EmptyResponse, session.state.value.freshReader.error)

        improver.freshReaderFailure = NoProviderException()
        session.runFreshReader()
        advanceUntilIdle()
        assertEquals(
            FreshReaderError.Failed(FailureReason.NoProvider),
            session.state.value.freshReader.error,
        )

        improver.freshReaderFailure = ImproveFailedException(FailureReason.ServiceUnavailable)
        session.runFreshReader()
        advanceUntilIdle()
        assertEquals(
            FreshReaderError.Failed(FailureReason.ServiceUnavailable),
            session.state.value.freshReader.error,
        )

        improver.freshReaderFailure = IllegalStateException("boom")
        session.runFreshReader()
        advanceUntilIdle()
        assertEquals(FreshReaderError.Unexpected, session.state.value.freshReader.error)
    }

    @Test
    fun scopeApplyAndUndoRestoresExactOriginalWithZeroCalls() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        val original = "troque a cor sem alterar o layout\r\n"
        session.updateText(original)

        session.applyScope(ScopeMode.ESSENCIAL, "pt")
        advanceUntilIdle()

        val applied = session.state.value.draft.text
        assertTrue(applied.startsWith(original))
        assertTrue(applied.contains("Escopo: Essencial"))
        assertTrue(applied.contains("\"sem alterar o layout\""))
        assertTrue(improver.calls.isEmpty())

        session.undo()
        assertEquals(original, session.state.value.draft.text)
        assertNull(session.state.value.undo)
        assertTrue(improver.calls.isEmpty())
    }

    @Test
    fun scopeReapplyAndRestoreOriginalKeepExactTextWithZeroCalls() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        val original = "Primeiro rode os testes. Depois corrija o erro; não publique."
        session.updateText(original)

        session.applyScope(ScopeMode.ESSENCIAL, "pt")
        session.applyScope(ScopeMode.LIVRE, "pt")
        val updated = session.state.value.draft.text
        assertTrue(updated.contains("Escopo: Exploração livre"))
        assertEquals(1, updated.split("\n\nEscopo: ").size - 1)

        session.applyScope(null, "pt")
        assertEquals(original, session.state.value.draft.text)
        assertTrue(improver.calls.isEmpty())
    }

    @Test
    fun scopeContinueDoesNotModifyDraftOrCreateUndoWithZeroCalls() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("continue")
        val rev = session.state.value.draft.revision

        for (mode in ScopeMode.entries) {
            session.applyScope(mode, "pt")
        }
        advanceUntilIdle()

        assertEquals("continue", session.state.value.draft.text)
        assertEquals(rev, session.state.value.draft.revision)
        assertNull(session.state.value.undo)
        assertTrue(improver.calls.isEmpty())
    }

    @Test
    fun scopeRestoreWhenUnappliedLeavesOriginalExactWithZeroCalls() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        val original = "corrija a busca sem mexer no banco"
        session.updateText(original)
        val rev = session.state.value.draft.revision

        session.applyScope(null, "pt")
        advanceUntilIdle()

        assertEquals(original, session.state.value.draft.text)
        assertEquals(rev, session.state.value.draft.revision)
        assertNull(session.state.value.undo)
        assertTrue(improver.calls.isEmpty())
    }
}
