package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.core.redactSecretsDetailed
import java.util.Collections
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class SwarmStreamingTest {
    private val accountA = AccountRef("simulado", "conta-a", null)

    private fun TestScope.newEngineScope(): CoroutineScope =
        CoroutineScope(StandardTestDispatcher(testScheduler) + Job())

    private fun singleTaskPlan(id: String = "A") = SwarmPlan(
        id = "plan-1",
        version = 1,
        mode = SwarmMode.Parallel,
        goal = "Analisar saída em streaming",
        budget = SwarmBudget(maxCalls = 1, maxConcurrency = 1, maxIterations = 1),
        tasks = listOf(
            SwarmTaskSpec(
                id = id,
                title = "Tarefa $id",
                role = SwarmRole.Worker,
                instructions = "Responder",
                account = accountA,
                modelId = "modelo-a",
            )
        ),
    )

    private fun idGen(): () -> String {
        val seq = AtomicInteger(0)
        return { "id-${seq.incrementAndGet()}" }
    }

    @Test
    fun secretSplitAcross80CharBoundaryIsMaskedDuringStreamingAndOnCompletion() = runTest {
        val secret1 = "sk-live1234567890abcdef1234567890"
        val secret2 = "sk-second9876543210fedcba98765432"
        val prefix = "a".repeat(70)
        val chunk1 = "$prefix ${secret1.substring(0, 12)}"
        val chunk2 = "${secret1.substring(12)} meio $secret2 ${"z".repeat(40)}\n"
        val full = chunk1 + chunk2

        val stream = MutableSharedFlow<AgentEvent>(extraBufferCapacity = 16)
        val now = AtomicLong(1_000L)
        val engineScope = newEngineScope()
        try {
            val engine = SwarmEngine(
                send = { stream },
                scope = engineScope,
                ids = idGen(),
                clock = { now.get() },
                persist = { true },
                redact = { redactSecretsDetailed(it).text },
            )
            assertTrue(engine.start(singleTaskPlan()))
            advanceUntilIdle()

            stream.tryEmit(AgentEvent.Started)
            stream.tryEmit(AgentEvent.Delta(chunk1))
            advanceUntilIdle()
            assertFalse(engine.state.value!!.tasks.getValue("A").partialText.contains(secret1))

            now.addAndGet(150L)
            stream.tryEmit(AgentEvent.Delta(chunk2))
            advanceUntilIdle()

            val partial = engine.state.value!!.tasks.getValue("A").partialText
            assertTrue(partial.contains("meio"))
            assertFalse("primeiro segredo vazou no parcial", partial.contains(secret1))
            assertFalse("segundo segredo vazou no parcial", partial.contains(secret2))
            assertTrue(partial.contains("[REDACTED_API_KEY_1]"))

            stream.tryEmit(AgentEvent.Completed(full))
            advanceUntilIdle()

            val run = engine.state.value!!
            assertEquals(SwarmTaskStatus.Completed, run.status)
            assertEquals(redactSecretsDetailed(full).text, run.artifacts.single().content)
            assertTrue(run.artifacts.single().content.contains("[REDACTED_API_KEY_1]"))
            assertTrue(run.artifacts.single().content.contains("[REDACTED_API_KEY_2]"))
        } finally {
            engineScope.cancel()
        }
    }

    @Test
    fun multilinePemPrivateKeyBlockIsHeldAndMaskedAcrossChunksAndOnCompletion() = runTest {
        val intro = "linha segura ".repeat(80) + "\n"
        val pemHeader = "-----BEGIN RSA PRIVATE KEY-----\n"
        val pemBody1 = "MIIEowIBAAKCAQEA0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ\n"
        val pemBody2 = "SECONDLINEOFSECRETKEYDATA0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQ\n"
        val pemFooter = "-----END RSA PRIVATE KEY-----\nfinalizacao segura.\n"
        val full = intro + pemHeader + pemBody1 + pemBody2 + pemFooter

        val stream = MutableSharedFlow<AgentEvent>(extraBufferCapacity = 16)
        val now = AtomicLong(1_000L)
        val engineScope = newEngineScope()
        try {
            val engine = SwarmEngine(
                send = { stream },
                scope = engineScope,
                ids = idGen(),
                clock = { now.get() },
                persist = { true },
                redact = { redactSecretsDetailed(it).text },
            )
            assertTrue(engine.start(singleTaskPlan()))
            advanceUntilIdle()

            stream.tryEmit(AgentEvent.Started)
            for (piece in listOf(intro, pemHeader, pemBody1, pemBody2, pemFooter)) {
                now.addAndGet(150L)
                stream.tryEmit(AgentEvent.Delta(piece))
                advanceUntilIdle()
                val partial = engine.state.value!!.tasks.getValue("A").partialText
                assertFalse("primeira linha PEM vazou: $partial", partial.contains("MIIEowIBAAKCAQEA"))
                assertFalse("segunda linha PEM vazou: $partial", partial.contains("SECONDLINEOFSECRETKEYDATA"))
            }

            stream.tryEmit(AgentEvent.Completed(full))
            advanceUntilIdle()

            val content = engine.state.value!!.artifacts.single().content
            assertEquals(redactSecretsDetailed(full).text, content)
            assertFalse(content.contains("MIIEowIBAAKCAQEA"))
            assertFalse(content.contains("SECONDLINEOFSECRETKEYDATA"))
            assertTrue(content.contains("[REDACTED_PRIVATE_KEY_1]"))
        } finally {
            engineScope.cancel()
        }
    }

    @Test
    fun streaming16KbResponsePerformsLinearRedactionWork() = runTest {
        suspend fun measureScannedChars(payloadLen: Int): Long {
            val line = "texto normal sem segredos para medir crescimento linear do streaming.\n"
            val full = buildString(payloadLen + line.length) {
                while (length < payloadLen) append(line)
            }.substring(0, payloadLen)

            val scanned = AtomicLong(0L)
            val now = AtomicLong(1_000L)
            val engineScope = newEngineScope()
            try {
                val engine = SwarmEngine(
                    send = {
                        flow {
                            emit(AgentEvent.Started)
                            var offset = 0
                            while (offset < full.length) {
                                val end = (offset + 80).coerceAtMost(full.length)
                                now.addAndGet(100L)
                                emit(AgentEvent.Delta(full.substring(offset, end)))
                                offset = end
                            }
                            emit(AgentEvent.Completed(full))
                        }
                    },
                    scope = engineScope,
                    ids = idGen(),
                    clock = { now.get() },
                    persist = { true },
                    redact = { text ->
                        scanned.addAndGet(text.length.toLong())
                        redactSecretsDetailed(text).text
                    },
                )
                assertTrue(engine.start(singleTaskPlan()))
                advanceUntilIdle()
                assertEquals(SwarmTaskStatus.Completed, engine.state.value!!.status)
            } finally {
                engineScope.cancel()
            }
            return scanned.get()
        }

        val scanned16k = measureScannedChars(16 * 1024)
        val scanned32k = measureScannedChars(32 * 1024)

        // O(L^2) para 16 KB em passos de 80 chars varreria ~1.67M chars (> 100x).
        assertTrue(
            "redação de 16 KB varreu $scanned16k chars (esperado O(L))",
            scanned16k < 20L * 16 * 1024,
        )
        val ratio = scanned32k.toDouble() / scanned16k.toDouble()
        assertTrue(
            "razão 32KB/16KB foi $ratio ($scanned32k / $scanned16k), indicando crescimento superlinear",
            ratio < 2.5,
        )
    }

    @Test
    fun partialUpdatesAreRateLimitedByElapsedTimeInAdditionToBufferGrowth() = runTest {
        val stream = MutableSharedFlow<AgentEvent>(extraBufferCapacity = 16)
        val chunk = "x".repeat(100)
        val now = AtomicLong(10_000L)
        val redactCalls = AtomicInteger(0)
        val engineScope = newEngineScope()
        try {
            val engine = SwarmEngine(
                send = { stream },
                scope = engineScope,
                ids = idGen(),
                clock = { now.get() },
                persist = { true },
                redact = {
                    redactCalls.incrementAndGet()
                    it
                },
            )
            assertTrue(engine.start(singleTaskPlan()))
            advanceUntilIdle()

            val afterPromptRedact = redactCalls.get()
            stream.tryEmit(AgentEvent.Started)
            stream.tryEmit(AgentEvent.Delta(chunk))
            advanceUntilIdle()
            assertEquals(100, engine.state.value!!.tasks.getValue("A").partialText.length)
            assertEquals(afterPromptRedact + 1, redactCalls.get())

            // Rajada dentro da janela de 100 ms não dispara novas redações nem atualizações parciais.
            repeat(4) {
                now.addAndGet(10L)
                stream.tryEmit(AgentEvent.Delta(chunk))
            }
            advanceUntilIdle()
            assertEquals(100, engine.state.value!!.tasks.getValue("A").partialText.length)
            assertEquals(afterPromptRedact + 1, redactCalls.get())

            // Após >= 100 ms, o próximo pedaço atualiza a prévia parcial.
            now.addAndGet(100L)
            stream.tryEmit(AgentEvent.Delta(chunk))
            advanceUntilIdle()
            assertEquals(600, engine.state.value!!.tasks.getValue("A").partialText.length)
            assertEquals(afterPromptRedact + 2, redactCalls.get())

            stream.tryEmit(AgentEvent.Completed(chunk.repeat(6)))
            advanceUntilIdle()
            assertEquals(SwarmTaskStatus.Completed, engine.state.value!!.status)
        } finally {
            engineScope.cancel()
        }
    }

    @Test
    fun backgroundDispatcherRunsPromptMaskingCollectionAndRedactionOffCallerThread() = runBlocking {
        val callerThread = Thread.currentThread().name
        val redactThreads = Collections.synchronizedList(mutableListOf<String>())
        val collectThreads = Collections.synchronizedList(mutableListOf<String>())
        val now = AtomicLong(1_000L)
        val bgScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val allowFinish = CompletableDeferred<Unit>()
        try {
            val engine = SwarmEngine(
                send = {
                    flow {
                        collectThreads += Thread.currentThread().name
                        emit(AgentEvent.Started)
                        emit(AgentEvent.Delta("inicio com sk-live1234567890abcdef1234567890 "))
                        allowFinish.await()
                        now.addAndGet(150L)
                        emit(AgentEvent.Delta("x".repeat(90)))
                        emit(AgentEvent.Completed("final com sk-live1234567890abcdef1234567890"))
                    }
                },
                scope = bgScope,
                ids = idGen(),
                clock = { now.get() },
                persist = { true },
                redact = { text ->
                    redactThreads += Thread.currentThread().name
                    redactSecretsDetailed(text).text
                },
            )

            assertTrue(engine.start(singleTaskPlan()))
            withTimeout(5_000L) {
                engine.state.first { run ->
                    run?.tasks?.get("A")?.partialText?.contains("[REDACTED_API_KEY_1]") == true
                }
            }
            allowFinish.complete(Unit)
            val finalRun = withTimeout(5_000L) {
                engine.state.first { it?.status == SwarmTaskStatus.Completed }
            }!!

            assertTrue(redactThreads.isNotEmpty())
            assertTrue(collectThreads.isNotEmpty())
            assertTrue(
                "redaction não pode rodar na thread chamadora ($callerThread): $redactThreads",
                redactThreads.none { it == callerThread },
            )
            assertTrue(
                "coleta de stream não pode rodar na thread chamadora ($callerThread): $collectThreads",
                collectThreads.none { it == callerThread },
            )
            assertEquals("final com [REDACTED_API_KEY_1]", finalRun.artifacts.single().content)
        } finally {
            bgScope.cancel()
        }
    }
}
