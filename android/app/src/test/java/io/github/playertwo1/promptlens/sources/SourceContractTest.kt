package io.github.playertwo1.promptlens.sources

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.history.ContractFixturesTest
import io.github.playertwo1.promptlens.agent.history.Decoded
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Valida todas as fixtures "source" de contratos.json e o round-trip do SourceCodec. */
class SourceContractTest {
    private fun sourceCases(): List<Triple<String, String, kotlinx.serialization.json.JsonObject>> =
        ContractFixturesTest.root().getValue("cases").jsonArray
            .map { it.jsonObject }
            .filter { it["contract"]?.jsonPrimitive?.content == "source" }
            .map {
                Triple(
                    it.getValue("name").jsonPrimitive.content,
                    it.getValue("expect").jsonPrimitive.content,
                    it.getValue("value").jsonObject,
                )
            }

    private fun outcome(result: Decoded<*>): String = when (result) {
        is Decoded.Ok -> "ok"
        is Decoded.Future -> "future"
        Decoded.Invalid -> "invalid"
    }

    @Test
    fun allSourceFixturesDecodeAsDeclared() {
        val cases = sourceCases()
        assertTrue("Deve haver casos 'source' em contratos.json", cases.isNotEmpty())
        cases.forEach { (name, expected, value) ->
            assertEquals("Fixture source/$name", expected, outcome(SourceCodec.decode(value)))
        }
    }

    @Test
    fun validSourceFixtureRoundTripsExactly() {
        val value = sourceCases().first { it.first == "valido" }.third
        val decoded = (SourceCodec.decode(value) as Decoded.Ok).value

        assertEquals("f1", decoded.id)
        assertEquals("proj-atlas", decoded.projectId)
        assertEquals(SourceKind.GitHub, decoded.kind)
        assertEquals(AccountRef("github", "conta-a", null), decoded.account)
        assertEquals("123456", decoded.itemId)
        assertEquals("atlas/README.md", decoded.name)
        assertEquals("README.md", decoded.path)
        assertEquals("0a1b2c3d", decoded.revision)
        assertEquals("text/markdown", decoded.mimeType)
        assertEquals(1000L, decoded.linkedAt)
        assertEquals(2000L, decoded.readAt)

        val roundTripped = (SourceCodec.decode(SourceCodec.encode(decoded)) as Decoded.Ok).value
        assertEquals(decoded, roundTripped)
    }

    @Test
    fun driveSourceWithoutPathOrReadAtRoundTrips() {
        val driveSource = SourceRef(
            id = "d1",
            projectId = "proj-atlas",
            kind = SourceKind.Drive,
            account = AccountRef("google", "conta-a", null),
            itemId = "doc_123-abc",
            name = "Especificação.gdoc",
            path = null,
            revision = "rev-1",
            mimeType = DriveClient.MIME_GOOGLE_DOC,
            linkedAt = 5000L,
            readAt = null,
        )

        val decoded = (SourceCodec.decode(SourceCodec.encode(driveSource)) as Decoded.Ok).value
        assertEquals(driveSource, decoded)
        assertNull(decoded.path)
        assertNull(decoded.readAt)
    }

    @Test
    fun unknownKindIsInvalid() {
        val invalidJson = """
            {
              "schema": 1,
              "id": "f1",
              "projectId": "proj-atlas",
              "kind": "dropbox",
              "account": { "provider": "dropbox", "account": "conta-a", "organization": null },
              "itemId": "1",
              "name": "doc",
              "path": null,
              "revision": "r1",
              "mimeType": "text/plain",
              "linkedAt": 100,
              "readAt": null
            }
        """.trimIndent()
        assertEquals(Decoded.Invalid, SourceCodec.decode(invalidJson))
    }
}
