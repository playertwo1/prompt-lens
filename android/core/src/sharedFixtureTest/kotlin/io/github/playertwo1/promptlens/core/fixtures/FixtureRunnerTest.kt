package io.github.playertwo1.promptlens.core.fixtures

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.InputStream

/**
 * Roda TODOS os casos de TODAS as fixtures. Mesmo código no JVM (`:core:test`) e no emulador
 * (`:app:connectedDebugAndroidTest`). Falha se algum caso falhar, se nada for executado, ou se
 * alguma fixture não tiver casos. Casos não portados aparecem no relatório com o motivo.
 */
class FixtureRunnerTest {

    @Test
    fun todosOsCasosDasFixturesPassamOuSaoListadosComoNaoPortados() {
        val report = FixtureSuite.run(::readFixture)
        println(report.summary())

        assertTrue("nenhum caso executado", report.total() > 0)
        assertEquals("fixtures sem cobertura", FixtureSuite.FIXTURES, report.counts.keys.toList())
        for ((nome, c) in report.counts) {
            assertTrue("fixture $nome sem casos", c.sum() > 0)
        }
        assertTrue(
            "casos com falha:\n" + report.failures.joinToString("\n"),
            report.failures.isEmpty(),
        )
    }

    /** Lê `fixtures/<nome>` como resource no JVM; no emulador, dos assets do pacote de teste. */
    private fun readFixture(fileName: String): String {
        val path = "fixtures/$fileName"
        val jvm = FixtureRunnerTest::class.java.classLoader?.getResourceAsStream(path)
        if (jvm != null) return jvm.use { it.readBytes().toString(Charsets.UTF_8) }
        return readAndroidAsset(path) ?: error("fixture ausente: $path")
    }

    /**
     * Acesso aos assets por reflexão: o `:core` não depende do Android. Retorna null fora de um
     * teste instrumentado (classe `InstrumentationRegistry` ausente).
     */
    private fun readAndroidAsset(path: String): String? {
        val registry = try {
            Class.forName("androidx.test.platform.app.InstrumentationRegistry")
        } catch (_: ClassNotFoundException) {
            return null
        }
        val instrumentation = registry.getMethod("getInstrumentation").invoke(null)
        val context = instrumentation.javaClass.getMethod("getContext").invoke(instrumentation)
        val assets = context.javaClass.getMethod("getAssets").invoke(context)
        val stream = assets.javaClass.getMethod("open", String::class.java).invoke(assets, path) as InputStream
        return stream.use { it.readBytes().toString(Charsets.UTF_8) }
    }
}
