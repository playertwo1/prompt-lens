package io.github.playertwo1.promptlens.agent

import org.junit.Assert

/** Asserções mínimas do pacote de teste (o projeto não usa kotlin-test). */
fun assertEquals(expected: Any?, actual: Any?) = Assert.assertEquals(expected, actual)

fun assertEquals(expected: Any?, actual: Any?, message: String) = Assert.assertEquals(message, expected, actual)

fun assertTrue(value: Boolean, message: String = "") = Assert.assertTrue(message, value)

fun assertFalse(value: Boolean, message: String = "") = Assert.assertFalse(message, value)

fun assertNull(value: Any?) = Assert.assertNull(value)

inline fun <reified T> assertIs(value: Any?): T {
    Assert.assertTrue("esperado ${T::class.simpleName}, veio $value", value is T)
    return value as T
}

suspend inline fun <reified T : Throwable> assertFailsWith(crossinline block: suspend () -> Unit): T {
    try {
        block()
    } catch (failure: Throwable) {
        if (failure is T) return failure
        throw AssertionError("exceção inesperada: $failure", failure)
    }
    throw AssertionError("nenhuma exceção ${T::class.simpleName}")
}
