package io.github.playertwo1.promptlens.core

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class QuickContextTest {
    private val atalhosDoc: JsonObject by lazy {
        val file = listOf(
            File("../../docs/qa/contexto/atalhos.json"),
            File("docs/qa/contexto/atalhos.json"),
        ).firstOrNull { it.exists() } ?: error("atalhos.json não encontrado")
        Json.parseToJsonElement(file.readText()).jsonObject
    }

    private fun JsonObject.str(key: String): String = getValue(key).jsonPrimitive.content

    @Test
    fun starterPackIncluiVinteETresAtalhosDasOndas1A4IguaisAoAtalhosJson() {
        val includedSlices = setOf("S19", "S20", "S21", "S22", "S24", "S25", "S26", "S27", "S28", "S29", "S30", "S32")
        val expected = atalhosDoc.getValue("atalhos").jsonArray
            .map { it.jsonObject }
            .filter { it.str("fatia") in includedSlices }
        assertEquals(23, expected.size)

        val pt = starterPack(StarterLanguage.PT_BR, 100L)
        val en = starterPack(StarterLanguage.EN, 100L)

        assertEquals(listOf(STARTER_FOLDER_ID, CONTEXT_QUALITY_FOLDER_ID), pt.folders.map { it.id })
        assertEquals(listOf(STARTER_FOLDER_ID, CONTEXT_QUALITY_FOLDER_ID), en.folders.map { it.id })
        assertEquals(listOf("Pacote Inicial", "Contexto e qualidade"), pt.folders.map { it.name })
        assertEquals(listOf("Starter Pack", "Context and quality"), en.folders.map { it.name })
        assertEquals(27, pt.prompts.size)
        assertEquals(27, en.prompts.size)

        for (item in expected) {
            val id = item.str("id")
            val pPt = pt.prompts.first { it.id == id }
            val pEn = en.prompts.first { it.id == id }
            assertEquals(CONTEXT_QUALITY_FOLDER_ID, pPt.folderId)
            assertEquals(CONTEXT_QUALITY_FOLDER_ID, pEn.folderId)
            assertNull("$id PT não deve fixar slot", pPt.pinSlot)
            assertNull("$id EN não deve fixar slot", pEn.pinSlot)
            assertNull("$id PT não deve ter trigger", pPt.trigger)
            assertNull("$id EN não deve ter trigger", pEn.trigger)
            assertEquals(item.str("titulo_pt"), pPt.title)
            assertEquals(item.str("titulo_en"), pEn.title)
            assertEquals(item.str("texto_pt"), pPt.text)
            assertEquals(item.str("texto_en"), pEn.text)
        }
    }

    @Test
    fun restaurarDuasVezesNaoDuplicaEPreservaEdicaoEFavoritoESlots() {
        val existing = sanitizeLibrary(
            QuickLibrary(
                folders = listOf(QuickFolder(STARTER_FOLDER_ID, "Pacote Inicial", updatedAt = 10L)),
                prompts = listOf(
                    QuickPrompt(
                        id = "starter-fix-bug",
                        title = "Meu Fix",
                        text = "texto custom",
                        folderId = STARTER_FOLDER_ID,
                        pinSlot = 1,
                        updatedAt = 10L,
                    ),
                    QuickPrompt(
                        id = "ctx-minimo-util",
                        title = "Editado",
                        text = "meu texto {{clipboard}}",
                        folderId = CONTEXT_QUALITY_FOLDER_ID,
                        pinSlot = 5,
                        updatedAt = 10L,
                    ),
                ),
            ),
        )

        val mergedOnce = mergeStarterPack(existing, StarterLanguage.PT_BR, 20L)
        assertEquals(2, mergedOnce.folders.size)
        assertEquals(27, mergedOnce.prompts.size)

        val editedStarter = mergedOnce.prompts.first { it.id == "starter-fix-bug" }
        assertEquals("Meu Fix", editedStarter.title)
        assertEquals("texto custom", editedStarter.text)
        assertEquals(1, editedStarter.pinSlot)

        val editedCtx = mergedOnce.prompts.first { it.id == "ctx-minimo-util" }
        assertEquals("Editado", editedCtx.title)
        assertEquals("meu texto {{clipboard}}", editedCtx.text)
        assertEquals(5, editedCtx.pinSlot)

        val slots = resolveSlots(mergedOnce.prompts, null)
        assertEquals("starter-fix-bug", slots[0]?.id)
        assertEquals("starter-review-diff", slots[1]?.id)
        assertEquals("starter-explain-code", slots[2]?.id)
        assertEquals("starter-refactor", slots[3]?.id)
        assertEquals("ctx-minimo-util", slots[4]?.id)
        assertTrue(slots.drop(5).all { it == null })

        val mergedTwice = mergeStarterPack(mergedOnce, StarterLanguage.PT_BR, 30L)
        assertEquals(2, mergedTwice.folders.size)
        assertEquals(27, mergedTwice.prompts.size)
        assertEquals(mergedOnce.prompts.map { it.id }, mergedTwice.prompts.map { it.id })
    }

    @Test
    fun variaveisExpandemNosAtalhosDeContextoEQualidade() {
        val pt = starterPack(StarterLanguage.PT_BR, 100L)
        val vars = Variables(
            workspace = "prompt-lens",
            branch = "feat/contexto-s19-s32",
            clipboard = "diff exemplo",
        )
        val ids = listOf(
            "ctx-reprovar",
            "ctx-comparar-prompts",
            "ctx-mapear-projeto",
            "ctx-organizar-contexto",
            "ctx-continuar-sessao",
            "ctx-auditar-docs",
            "ctx-revisar-arquitetura",
            "ctx-pre-mortem",
            "ctx-jornada-usuario",
            "ctx-prontidao",
            "ctx-reversao",
        )
        for (id in ids) {
            val prompt = pt.prompts.first { it.id == id }
            val run = runQuick(prompt, vars)
            assertTrue(run.text.endsWith("diff exemplo"))
            assertEquals(DeliveryMode.INSERT, run.mode)
        }
        val mapRun = runQuick(pt.prompts.first { it.id == "ctx-mapear-projeto" }, vars)
        assertTrue(mapRun.text.contains("prompt-lens"))
        assertTrue(mapRun.text.contains("feat/contexto-s19-s32"))
        val archRun = runQuick(pt.prompts.first { it.id == "ctx-revisar-arquitetura" }, vars)
        assertTrue(archRun.text.contains("prompt-lens"))
        assertTrue(archRun.text.contains("feat/contexto-s19-s32"))
    }
}
