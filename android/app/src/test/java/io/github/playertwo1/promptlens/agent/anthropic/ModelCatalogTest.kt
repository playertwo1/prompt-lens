package io.github.playertwo1.promptlens.agent.anthropic

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.history.ContractFixturesTest
import io.github.playertwo1.promptlens.agent.history.Decoded
import io.github.playertwo1.promptlens.agent.history.SessionCodec
import io.github.playertwo1.promptlens.agent.history.str
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.yield
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ModelCatalogTest {
    @get:Rule
    val temp = TemporaryFolder()

    private val ref = AccountRef("anthropic", "conta-a", "org-a")
    private var now = 1_000L
    private var answer: suspend (AccountRef) -> ModelPage = { page("modelo-x") }

    private fun page(vararg ids: String) = ModelPage(ids.map { CatalogModel(it, it.uppercase()) }, false, ids.lastOrNull(), null)

    private fun catalog(baseUrl: String = "https://exemplo.invalid") =
        ModelCatalog(temp.root, baseUrl, { ref, _ -> answer(ref) }, { now }, ttlMs = 100)

    @Test
    fun `catalog fixtures decode as declared`() {
        val cases = ContractFixturesTest.root().getValue("cases").jsonArray.map { it.jsonObject }
            .filter { it.str("contract") == "catalog" }
        assertTrue(cases.isNotEmpty())
        cases.forEach { case ->
            val result = CatalogCodec.decode(case.getValue("value") as JsonObject)
            val outcome = when (result) {
                is Decoded.Ok -> "ok"
                is Decoded.Future -> "future"
                Decoded.Invalid -> "invalid"
            }
            assertEquals(case.str("name"), case.str("expect"), outcome)
            if (result is Decoded.Ok) {
                assertEquals(listOf("modelo-x", "modelo-y"), result.value.models.map { it.id })
                val again = CatalogCodec.decode(SessionCodec.parse(CatalogCodec.encode(result.value))!!)
                assertEquals(result, again)
            }
        }
    }

    @Test
    fun `cache survives restart, expires and is separated by base url and account`() = runBlocking {
        catalog().refresh(ref)
        answer = { throw CatalogFailure(AgentFailure.Offline) }

        assertEquals(listOf("modelo-x"), (catalog().refresh(ref) as CatalogState.Loaded).models.map { it.id })
        assertNull(catalog("https://outro.invalid").load(ref))
        assertNull(catalog().load(ref.copy(organizationId = "org-b")))
        assertNull(catalog().load(ref.copy(accountId = "conta-b")))

        now += 100
        val offline = catalog().refresh(ref) as CatalogState.Offline
        assertTrue(offline.cached!!.stale)
        assertEquals(listOf("modelo-x"), offline.cached.models.map { it.id })
    }

    @Test
    fun `empty and failed are typed states`() = runBlocking {
        answer = { page() }
        val catalog = catalog()
        assertEquals(CatalogState.Loading, catalog.state(ref).value)
        assertEquals(CatalogState.Empty, catalog.refresh(ref))

        answer = { throw CatalogFailure(AgentFailure.ServiceUnavailable) }
        assertEquals(CatalogState.Failed(AgentFailure.ServiceUnavailable), catalog.refresh(ref, force = true))
        assertEquals(CatalogState.Failed(AgentFailure.ServiceUnavailable), catalog.state(ref).value)
    }

    @Test
    fun `late response after invalidation is dropped`() = runBlocking {
        val gate = CompletableDeferred<Unit>()
        var asked = false
        answer = {
            asked = true
            gate.await()
            page("modelo-x")
        }
        val catalog = catalog()
        val pending = async { catalog.refresh(ref) }
        while (!asked) yield()
        assertEquals(CatalogState.Loading, catalog.state(ref).value)

        catalog.invalidate(ref)
        gate.complete(Unit)

        assertEquals(CatalogState.Failed(AgentFailure.Unexpected), pending.await())
        assertNull(catalog.cached(ref))
        assertNull(catalog().load(ref))
    }
}
