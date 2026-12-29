package io.github.playertwo1.promptlens.core

import org.junit.Assert.assertTrue
import org.junit.Test
import java.lang.management.ManagementFactory

/**
 * Desempenho da redação em 1 MiB de entradas patológicas (sem retrocesso catastrófico).
 * O limite de 10 s é de CPU da própria thread, para outra carga na máquina não reprovar o teste; o `timeout`
 * do JUnit só interrompe um travamento.
 */
class RedactionPerformanceTest {

    private val umMiB = 1024 * 1024

    private fun rodaTudo(texto: String) {
        val relogio = ManagementFactory.getThreadMXBean()
        val inicio = relogio.currentThreadCpuTime
        redactSecretsDetailed(texto)
        redactCodeWithEntries(texto)
        redactFileWithEntries("config.env", texto)
        redactFileWithEntries("notas.txt", texto)
        redactAttachmentDetailed("anexo.txt", texto)
        containsSecret(texto)
        val gastoMs = (relogio.currentThreadCpuTime - inicio) / 1_000_000
        assertTrue("redação gastou $gastoMs ms de CPU", gastoMs < LIMITE_CPU_MS)
    }

    @Test(timeout = TRAVADO_MS)
    fun umMiBDeA() {
        rodaTudo("a".repeat(umMiB))
    }

    @Test(timeout = TRAVADO_MS)
    fun umMiBDeSkRepetido() {
        rodaTudo("sk-".repeat(umMiB / 3))
    }

    @Test(timeout = TRAVADO_MS)
    fun umMiBDeBeginRepetido() {
        rodaTudo("-----BEGIN".repeat(umMiB / 10))
    }

    private companion object {
        const val LIMITE_CPU_MS = 10_000L
        const val TRAVADO_MS = 120_000L
    }
}
