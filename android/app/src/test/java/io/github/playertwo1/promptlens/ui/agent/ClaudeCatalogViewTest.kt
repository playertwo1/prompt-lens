package io.github.playertwo1.promptlens.ui.agent

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.catalog.CatalogModel
import io.github.playertwo1.promptlens.agent.catalog.CatalogState
import io.github.playertwo1.promptlens.agent.gemini.GeminiApiAdapter
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ClaudeCatalogViewTest {
    private val account = AccountRef("anthropic-teste", "conta")
    private val fresh = CatalogState.Loaded(listOf(CatalogModel("modelo-a", "A")), fetchedAt = 1, stale = false)

    private fun session(id: String, model: String, at: Long, ref: AccountRef = account) = ChatSession(
        id = id, title = id, account = ref, accountName = "", modelId = model, modelName = model,
        messages = emptyList(), revision = 0, activeRequestId = null, updatedAt = at,
    )

    @Test
    fun `only a confirmed list allows choosing`() {
        assertTrue(catalogView(fresh, null).confirmed)
        assertFalse(catalogView(fresh.copy(stale = true), null).confirmed)
        assertFalse(catalogView(CatalogState.Offline(fresh), null).confirmed)
        assertEquals(CatalogView(fresh, confirmed = false), catalogView(CatalogState.Loading, fresh))
        assertEquals(CatalogView(null, confirmed = false), catalogView(CatalogState.Failed(AgentFailure.Forbidden("x")), fresh))
    }

    @Test
    fun `sessions of removed models show the latest of each one`() {
        val legacy = session("antiga", "modelo-a", 1, AccountRef("claude", "x"))
        val sessions = listOf(
            legacy,
            session("ok", "modelo-a", 9),
            session("velha", "modelo-z", 2),
            session("nova", "modelo-z", 5),
            session("outra-conta", "modelo-z", 8, AccountRef("anthropic-teste", "outra")),
        )
        assertEquals(listOf("nova", "antiga"), sessionsWithoutModel(sessions, account, catalogView(fresh, null)).map { it.id })
        // Sem confirmação não se afirma que o modelo saiu.
        val offline = catalogView(CatalogState.Offline(fresh), null)
        assertEquals(listOf("antiga"), sessionsWithoutModel(sessions, account, offline).map { it.id })
        assertEquals(3, sessionsWithoutModel(sessions, account, catalogView(CatalogState.Empty, null)).size)
    }

    @Test
    fun `gemini catalog shows only orphaned sessions for that gemini account`() {
        val geminiAccount = AccountRef(GeminiApiAdapter.PROVIDER_ID, "conta-g")
        val legacyClaude = session("claude-antiga", "modelo-a", 10, AccountRef("claude", "x"))
        val sessions = listOf(
            legacyClaude,
            session("gemini-ok", "modelo-a", 9, geminiAccount),
            session("gemini-velha", "modelo-z", 2, geminiAccount),
            session("gemini-nova", "modelo-z", 5, geminiAccount),
            session("gemini-outra", "modelo-z", 8, AccountRef(GeminiApiAdapter.PROVIDER_ID, "outra")),
        )
        assertEquals(
            listOf("gemini-nova"),
            sessionsWithoutModel(sessions, geminiAccount, catalogView(fresh, null)).map { it.id },
        )
        val offline = catalogView(CatalogState.Offline(fresh), null)
        assertTrue(sessionsWithoutModel(sessions, geminiAccount, offline).isEmpty())
    }
}
