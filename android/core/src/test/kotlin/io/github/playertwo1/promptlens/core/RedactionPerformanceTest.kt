package io.github.playertwo1.promptlens.core

import org.junit.Test

/**
 * Desempenho da redação em 1 MiB de entradas patológicas (sem retrocesso catastrófico).
 * Cada entrada tem limite de 10 s por teste; o estouro falha pelo `timeout` do JUnit.
 */
class RedactionPerformanceTest {

    private val umMiB = 1024 * 1024

    private fun rodaTudo(texto: String) {
        redactSecretsDetailed(texto)
        redactCodeWithEntries(texto)
        redactFileWithEntries("config.env", texto)
        redactFileWithEntries("notas.txt", texto)
        redactAttachmentDetailed("anexo.txt", texto)
        containsSecret(texto)
    }

    @Test(timeout = 10_000)
    fun umMiBDeA() {
        rodaTudo("a".repeat(umMiB))
    }

    @Test(timeout = 10_000)
    fun umMiBDeSkRepetido() {
        rodaTudo("sk-".repeat(umMiB / 3))
    }

    @Test(timeout = 10_000)
    fun umMiBDeBeginRepetido() {
        rodaTudo("-----BEGIN".repeat(umMiB / 10))
    }
}
