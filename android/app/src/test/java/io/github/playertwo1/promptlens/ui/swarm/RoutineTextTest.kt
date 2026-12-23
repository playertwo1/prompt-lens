package io.github.playertwo1.promptlens.ui.swarm

import org.junit.Assert.assertEquals
import org.junit.Test

class RoutineTextTest {
    private fun read(content: String) = routineMarkdown(
        content,
        linkedMapOf("plano" to "Plano", "etapas" to "Etapas", "parecer" to "Parecer", "pendencias" to "Pendências"),
        mapOf("approve" to "Aprovado"),
        "Nenhum item.",
    )

    @Test
    fun fieldsReadAsTextInReadingOrder() {
        assertEquals(
            "**Parecer**\n\nAprovado\n\n**Pendências**\n\nNenhum item.\n\n**extra**\n\nx",
            read("""{"pendencias":[],"parecer":"approve","extra":"x"}"""),
        )
        assertEquals("**Plano**\n\nFazer\n\n**Etapas**\n\n- a\n- b", read("""{"etapas":["a","b"],"plano":"Fazer"}"""))
    }

    @Test
    fun anythingOutsideTheContractStaysAsItCame() {
        listOf("texto livre", "{}", """{"n":1}""", """{"lista":[1]}""").forEach { assertEquals(it, read(it)) }
    }
}
