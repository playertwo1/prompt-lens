package io.github.playertwo1.promptlens.codex

import org.junit.Assert

// Asserções mínimas sobre JUnit 4, com a mesma forma de kotlin.test, para não adicionar dependências.

fun assertTrue(actual: Boolean, message: String? = null) = Assert.assertTrue(message ?: "esperado true", actual)

fun assertFalse(actual: Boolean, message: String? = null) = Assert.assertFalse(message ?: "esperado false", actual)

fun <T> assertEquals(expected: T, actual: T, message: String? = null) =
    Assert.assertEquals(message, expected, actual)

fun assertNull(actual: Any?, message: String? = null) = Assert.assertNull(message, actual)

fun <T : Any> assertNotNull(actual: T?, message: String? = null): T {
    Assert.assertNotNull(message, actual)
    return actual!!
}

inline fun <reified T> assertIs(actual: Any?, message: String? = null): T {
    Assert.assertTrue(message ?: "esperado ${T::class.simpleName}, obtido $actual", actual is T)
    return actual as T
}

inline fun <reified T : Throwable> assertFailsWith(block: () -> Unit): T {
    try {
        block()
    } catch (e: Throwable) {
        if (e is T) return e
        throw AssertionError("exceção inesperada: ${e::class.simpleName}", e)
    }
    Assert.fail("esperada ${T::class.simpleName}")
    throw IllegalStateException("inalcançável")
}

/** Espera uma condição (polling). Falha se não ocorrer no prazo. */
fun waitUntil(timeoutMs: Long = 5_000, condition: () -> Boolean) {
    val deadline = System.currentTimeMillis() + timeoutMs
    while (!condition()) {
        if (System.currentTimeMillis() > deadline) Assert.fail("condição não ocorreu em ${timeoutMs} ms")
        Thread.sleep(10)
    }
}
