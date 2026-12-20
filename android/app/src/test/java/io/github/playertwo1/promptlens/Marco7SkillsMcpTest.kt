package io.github.playertwo1.promptlens

import io.github.playertwo1.promptlens.agent.autonomy.AutonomyMode
import io.github.playertwo1.promptlens.github.OkHttpGitHubApiClient
import io.github.playertwo1.promptlens.mcp.McpCatalogStore
import io.github.playertwo1.promptlens.mcp.McpConnectionManager
import io.github.playertwo1.promptlens.mcp.McpPermissionDecision
import io.github.playertwo1.promptlens.mcp.McpPermissionGate
import io.github.playertwo1.promptlens.mcp.McpSecurityException
import io.github.playertwo1.promptlens.mcp.McpServerState
import io.github.playertwo1.promptlens.mcp.McpTransport
import io.github.playertwo1.promptlens.mcp.McpValidationException
import io.github.playertwo1.promptlens.skills.AgentProfileStore
import io.github.playertwo1.promptlens.skills.SkillCompatibility
import io.github.playertwo1.promptlens.skills.SkillConflictException
import io.github.playertwo1.promptlens.skills.SkillGitHubImporter
import io.github.playertwo1.promptlens.skills.SkillScope
import io.github.playertwo1.promptlens.skills.SkillStore
import java.util.Base64
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import okhttp3.mockwebserver.Dispatcher
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class Marco7SkillsMcpTest {
    // --- A4f: Biblioteca local e editor de skills ---

    @Test
    fun a4f_skillCrudScopeIsolationAndEnableDisable() {
        val store = SkillStore()
        val globalSkill = store.create(
            name = "Revisão Geral",
            markdownContent = "# Revisão Geral\nVerifique clareza e testes.",
            scope = SkillScope.GLOBAL,
            tags = listOf("review", "qa"),
        )
        val projASkill = store.create(
            name = "Lint Android",
            markdownContent = "# Lint Android\n```bash\n./gradlew lint\n```",
            scope = SkillScope.PROJECT,
            projectId = "proj-a",
        )
        val projBSkill = store.create(
            name = "Lint Rust",
            markdownContent = "# Lint Rust\nRode clippy.",
            scope = SkillScope.PROJECT,
            projectId = "proj-b",
        )

        assertEquals(SkillCompatibility.PARTIAL, projASkill.compatibility)
        assertTrue(projASkill.detectedScripts.contains("bash"))

        val forProjA = store.listForProject("proj-a").map { it.id }
        assertTrue(globalSkill.id in forProjA)
        assertTrue(projASkill.id in forProjA)
        assertFalse(projBSkill.id in forProjA)

        store.setEnabled(globalSkill.id, false)
        val enabledProjA = store.listForProject("proj-a", onlyEnabled = true).map { it.id }
        assertFalse(globalSkill.id in enabledProjA)
        assertTrue(projASkill.id in enabledProjA)

        val updated = store.update(globalSkill.id, markdownContent = "# Revisão Atualizada\nNovo texto.")
        assertEquals(2, updated.version)
        assertTrue(updated.hasLocalEdits)

        assertTrue(store.delete(projBSkill.id))
        assertEquals(2, store.listAll().size)
    }

    // --- A4g: Importação pelo GitHub e atualização de skills ---

    @Test
    fun a4g_githubImportPreviewAndLocalConflictDetection() = runBlocking {
        val server = MockWebServer()
        server.start()
        try {
            val sha1 = "a".repeat(40)
            val sha2 = "b".repeat(40)
            val contentV1 = Base64.getEncoder().encodeToString("# Skill Remota\nInstrução v1".toByteArray())
            val contentV2 = Base64.getEncoder().encodeToString("# Skill Remota\nInstrução v2".toByteArray())

            server.enqueue(MockResponse().setBody("""{"object":{"sha":"$sha1"}}"""))
            server.enqueue(MockResponse().setBody("""{"content":"$contentV1","encoding":"base64"}"""))

            val api = OkHttpGitHubApiClient(apiBaseUrl = server.url("/").toString().trimEnd('/'))
            val store = SkillStore()
            val importer = SkillGitHubImporter(api, store)

            val preview1 = importer.previewFromGitHub("tok", "owner", "repo", "main", "skills/SKILL.md")
            assertFalse(preview1.isUpdate)
            assertFalse(preview1.hasLocalConflict)
            assertEquals(sha1, preview1.githubOrigin.sha)

            val installed = importer.confirmInstall(preview1)
            assertEquals("Skill Remota", installed.name)

            // Simula edição local antes da atualização remota
            store.update(installed.id, markdownContent = "# Skill Remota\nEdição local")

            server.enqueue(MockResponse().setBody("""{"object":{"sha":"$sha2"}}"""))
            server.enqueue(MockResponse().setBody("""{"content":"$contentV2","encoding":"base64"}"""))

            val preview2 = importer.previewFromGitHub("tok", "owner", "repo", "main", "skills/SKILL.md")
            assertTrue(preview2.isUpdate)
            assertTrue(preview2.hasLocalConflict)

            var conflictThrown = false
            try {
                importer.confirmInstall(preview2, overwriteLocalEdits = false)
            } catch (_: SkillConflictException) {
                conflictThrown = true
            }
            assertTrue(conflictThrown)

            val overwritten = importer.confirmInstall(preview2, overwriteLocalEdits = true)
            assertEquals(sha2, overwritten.githubOrigin?.sha)
            assertFalse(overwritten.hasLocalEdits)
        } finally {
            server.shutdown()
        }
    }

    // --- A4h: Perfis personalizados, combinações e comandos do balão ---

    @Test
    fun a4h_profilesCommandsAndAutonomyCeiling() {
        val store = AgentProfileStore()
        val auditor = store.create(
            name = "Auditor",
            preferredModel = "gemini-2.5-pro",
            preferredEffort = "high",
            activeSkillIds = listOf("s1", "s2"),
            defaultAutonomy = AutonomyMode.Advanced,
            maxAllowedAutonomy = AutonomyMode.Moderate,
            commands = listOf("/audit", "/review"),
            readOnly = true,
        )

        assertEquals(AutonomyMode.Moderate, auditor.defaultAutonomy)
        assertEquals(AutonomyMode.Moderate, store.effectiveAutonomy(auditor, AutonomyMode.Advanced))
        assertFalse(store.canWrite(auditor, AutonomyMode.Advanced))
        assertNotNull(store.findByCommand("/audit"))
        assertEquals(null, store.findByCommand("audit"))
    }

    // --- A4i: Central MCP, catálogo e importação ---

    @Test
    fun a4i_mcpCatalogImportValidationAndSecretRejection() {
        val catalog = McpCatalogStore()
        val validJson = """
            {
              "mcpServers": {
                "docs-remote": {
                  "url": "https://mcp.example.com/rpc"
                },
                "local-lint": {
                  "command": "kotlin-lint"
                }
              }
            }
        """.trimIndent()

        val imported = catalog.importFromJson(validJson)
        assertEquals(2, imported.size)
        assertTrue(imported.all { it.state == McpServerState.DISABLED })
        assertEquals(McpTransport.HTTPS_REMOTE, imported.first { it.name == "docs-remote" }.transport)
        assertEquals(McpTransport.LOCAL_RESTRICTED, imported.first { it.name == "local-lint" }.transport)

        var invalidThrown = false
        try {
            catalog.importFromJson("{invalid")
        } catch (_: McpValidationException) {
            invalidThrown = true
        }
        assertTrue(invalidThrown)

        var secretThrown = false
        try {
            catalog.importFromJson(
                """
                {
                  "mcpServers": {
                    "leaky": {
                      "url": "https://mcp.example.com/rpc",
                      "headers": {
                        "Authorization": "Bearer sk-secret-12345"
                      }
                    }
                  }
                }
                """.trimIndent(),
            )
        } catch (_: McpSecurityException) {
            secretThrown = true
        }
        assertTrue(secretThrown)
    }

    // --- A4j: Conexões remotas, autenticação e execução local ---

    @Test
    fun a4j_remoteJsonRpcRejectsInsecureHttpAndBlocksArbitraryBinary() = runBlocking {
        val server = MockWebServer()
        server.start()
        try {
            server.enqueue(
                MockResponse()
                    .setHeader("Content-Type", "application/json")
                    .setHeader("Mcp-Session-Id", "sess-init-1")
                    .setBody("""{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26","capabilities":{}}}"""),
            )
            server.enqueue(MockResponse().setResponseCode(202))
            server.enqueue(
                MockResponse()
                    .setHeader("Content-Type", "application/json")
                    .setBody("""{"jsonrpc":"2.0","id":2,"result":{"ok":true}}"""),
            )
            val manager = McpConnectionManager()
            val catalog = McpCatalogStore()
            val remote = catalog.registerManual(
                name = "local-test-rpc",
                transport = McpTransport.HTTPS_REMOTE,
                endpointUrl = server.url("/rpc").toString(),
            )
            manager.setCredential(remote.id, "tok-123")
            val result = manager.callRemoteTool(
                server = remote,
                toolName = "search",
                arguments = buildJsonObject { put("q", "promptlens") },
            )
            assertTrue(result.success)

            val initReq = server.takeRequest()
            assertEquals("Bearer tok-123", initReq.getHeader("Authorization"))
            assertEquals(McpConnectionManager.ACCEPT_HEADER, initReq.getHeader("Accept"))
            assertTrue(initReq.getHeader("Content-Type").orEmpty().startsWith("application/json"))
            val initBody = Json.parseToJsonElement(initReq.body.readUtf8()).jsonObject
            assertEquals("initialize", initBody["method"]?.jsonPrimitive?.content)
            assertEquals(
                McpConnectionManager.PROTOCOL_VERSION,
                initBody["params"]?.jsonObject?.get("protocolVersion")?.jsonPrimitive?.content,
            )

            val notifyReq = server.takeRequest()
            assertEquals("sess-init-1", notifyReq.getHeader("Mcp-Session-Id"))
            assertEquals(McpConnectionManager.ACCEPT_HEADER, notifyReq.getHeader("Accept"))
            val notifyBody = Json.parseToJsonElement(notifyReq.body.readUtf8()).jsonObject
            assertEquals("notifications/initialized", notifyBody["method"]?.jsonPrimitive?.content)

            val callReq = server.takeRequest()
            assertEquals("Bearer tok-123", callReq.getHeader("Authorization"))
            assertEquals("sess-init-1", callReq.getHeader("Mcp-Session-Id"))
            assertEquals(McpConnectionManager.ACCEPT_HEADER, callReq.getHeader("Accept"))

            val insecure = catalog.registerManual(
                name = "insecure-http",
                transport = McpTransport.HTTPS_REMOTE,
                endpointUrl = "http://evil.example.com/rpc",
            )
            var httpRejected = false
            try {
                manager.callRemoteTool(insecure, "search")
            } catch (_: McpSecurityException) {
                httpRejected = true
            }
            assertTrue(httpRejected)

            val arbitraryLocal = catalog.registerManual(
                name = "arbitrary-bin",
                transport = McpTransport.LOCAL_RESTRICTED,
                localCommand = "rm -rf /",
            )
            var binaryBlocked = false
            try {
                manager.validateLocalExecution(arbitraryLocal)
            } catch (_: McpSecurityException) {
                binaryBlocked = true
            }
            assertTrue(binaryBlocked)
        } finally {
            server.shutdown()
        }
    }

    @Test
    fun a4j_streamableHttpSseResponseAndMultiPageToolsDiscovery() = runBlocking {
        val server = MockWebServer()
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val body = Json.parseToJsonElement(request.body.readUtf8()).jsonObject
                val method = body["method"]?.jsonPrimitive?.content
                val id = body["id"]?.jsonPrimitive?.content
                return when (method) {
                    "initialize" -> MockResponse()
                        .setResponseCode(200)
                        .setHeader("Content-Type", "text/event-stream")
                        .setHeader("Mcp-Session-Id", "sess-sse-42")
                        .setBody(
                            """
                            : keepalive
                            event: message
                            data: {"jsonrpc":"2.0","method":"notifications/progress","params":{"progress":1}}

                            event: message
                            data: {"jsonrpc":"2.0","id":$id,"result":{"protocolVersion":"2025-03-26","capabilities":{"tools":{}}}}

                            """.trimIndent(),
                        )
                    "notifications/initialized" -> {
                        if (request.getHeader("Mcp-Session-Id") != "sess-sse-42") {
                            MockResponse().setResponseCode(400)
                        } else {
                            MockResponse().setResponseCode(202)
                        }
                    }
                    "tools/list" -> {
                        val cursor = body["params"]?.jsonObject?.get("cursor")?.jsonPrimitive?.content
                        if (cursor == null) {
                            MockResponse()
                                .setResponseCode(200)
                                .setHeader("Content-Type", "application/json")
                                .setBody(
                                    """{"jsonrpc":"2.0","id":$id,"result":{"tools":[{"name":"read_notes","description":"Reads notes","annotations":{"readOnlyHint":true}}],"nextCursor":"page-2"}}""",
                                )
                        } else {
                            MockResponse()
                                .setResponseCode(200)
                                .setHeader("Content-Type", "text/event-stream")
                                .setBody(
                                    """
                                    data: {"jsonrpc":"2.0","id":$id,"result":{"tools":[{"name":"delete_note","description":"Deletes a note","annotations":{"destructiveHint":true}}],"nextCursor":null}}

                                    """.trimIndent(),
                                )
                        }
                    }
                    "tools/call" -> MockResponse()
                        .setResponseCode(200)
                        .setHeader("Content-Type", "text/event-stream")
                        .setBody(
                            """
                            data: {"jsonrpc":"2.0","method":"notifications/message","params":{"level":"info","data":"working"}}

                            data: {"jsonrpc":"2.0","id":$id,"result":{"content":[{"type":"text","text":"sse-ok"}]}}

                            """.trimIndent(),
                        )
                    else -> MockResponse().setResponseCode(400)
                }
            }
        }
        server.start()
        try {
            val manager = McpConnectionManager()
            val catalog = McpCatalogStore()
            val remote = catalog.registerManual(
                name = "sse-server",
                transport = McpTransport.HTTPS_REMOTE,
                endpointUrl = server.url("/mcp").toString(),
            )
            manager.setCredential(remote.id, "tok-sse")

            val discovery = manager.discoverTools(remote, catalog)
            assertTrue(discovery.success)
            assertEquals(2, discovery.tools.size)
            assertEquals("read_notes", discovery.tools[0].name)
            assertFalse(discovery.tools[0].isWriteOperation)
            assertEquals("delete_note", discovery.tools[1].name)
            assertTrue(discovery.tools[1].isWriteOperation)

            val stored = catalog.get(remote.id)
            assertNotNull(stored)
            assertEquals(McpServerState.CONNECTED, stored?.state)
            assertEquals(2, stored?.discoveredTools?.size)
            assertEquals("sess-sse-42", manager.sessionIdFor(remote.id))

            val callRes = manager.callRemoteTool(remote, "read_notes")
            assertTrue(callRes.success)
            assertTrue(callRes.resultJson.orEmpty().contains("sse-ok"))
        } finally {
            server.shutdown()
        }
    }

    @Test
    fun a4j_expiredSession404ReinitializesOnceAndDisconnectSendsDelete() = runBlocking {
        val server = MockWebServer()
        var sessionCounter = 0
        var expiredOnce = false
        var deleteSessionHeader: String? = null
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                if (request.method == "DELETE") {
                    deleteSessionHeader = request.getHeader("Mcp-Session-Id")
                    return MockResponse().setResponseCode(204)
                }
                val body = Json.parseToJsonElement(request.body.readUtf8()).jsonObject
                val method = body["method"]?.jsonPrimitive?.content
                val id = body["id"]?.jsonPrimitive?.content
                return when (method) {
                    "initialize" -> {
                        sessionCounter += 1
                        MockResponse()
                            .setResponseCode(200)
                            .setHeader("Content-Type", "application/json")
                            .setHeader("Mcp-Session-Id", "sess-$sessionCounter")
                            .setBody("""{"jsonrpc":"2.0","id":$id,"result":{"protocolVersion":"2025-03-26","capabilities":{}}}""")
                    }
                    "notifications/initialized" -> MockResponse().setResponseCode(202)
                    "tools/call" -> {
                        val sid = request.getHeader("Mcp-Session-Id")
                        if (sid == "sess-1" && !expiredOnce) {
                            expiredOnce = true
                            MockResponse().setResponseCode(404).setBody("Session expired")
                        } else if (sid == "sess-2") {
                            MockResponse()
                                .setResponseCode(200)
                                .setHeader("Content-Type", "application/json")
                                .setBody("""{"jsonrpc":"2.0","id":$id,"result":{"recovered":true}}""")
                        } else {
                            MockResponse().setResponseCode(400)
                        }
                    }
                    else -> MockResponse().setResponseCode(400)
                }
            }
        }
        server.start()
        try {
            val manager = McpConnectionManager()
            val catalog = McpCatalogStore()
            val remote = catalog.registerManual(
                name = "expiring-server",
                transport = McpTransport.HTTPS_REMOTE,
                endpointUrl = server.url("/mcp").toString(),
            )
            val result = manager.callRemoteTool(remote, "ping")
            assertTrue(result.success)
            assertTrue(result.resultJson.orEmpty().contains("recovered"))
            assertEquals(2, sessionCounter)
            assertEquals("sess-2", manager.sessionIdFor(remote.id))

            manager.disconnectAndAwait(remote.id)
            assertNull(manager.sessionIdFor(remote.id))
            assertEquals("sess-2", deleteSessionHeader)
        } finally {
            server.shutdown()
        }
    }

    @Test
    fun a4j_toolsListEnforcesMaxPageLimitAndMarksError() = runBlocking {
        val server = MockWebServer()
        var page = 0
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val body = Json.parseToJsonElement(request.body.readUtf8()).jsonObject
                val method = body["method"]?.jsonPrimitive?.content
                val id = body["id"]?.jsonPrimitive?.content
                return when (method) {
                    "initialize" -> MockResponse()
                        .setResponseCode(200)
                        .setHeader("Content-Type", "application/json")
                        .setBody("""{"jsonrpc":"2.0","id":$id,"result":{"protocolVersion":"2025-03-26","capabilities":{}}}""")
                    "notifications/initialized" -> MockResponse().setResponseCode(202)
                    "tools/list" -> {
                        page += 1
                        MockResponse()
                            .setResponseCode(200)
                            .setHeader("Content-Type", "application/json")
                            .setBody("""{"jsonrpc":"2.0","id":$id,"result":{"tools":[{"name":"t$page"}],"nextCursor":"cursor-$page"}}""")
                    }
                    else -> MockResponse().setResponseCode(400)
                }
            }
        }
        server.start()
        try {
            val manager = McpConnectionManager()
            val catalog = McpCatalogStore()
            val remote = catalog.registerManual(
                name = "infinite-cursor",
                transport = McpTransport.HTTPS_REMOTE,
                endpointUrl = server.url("/mcp").toString(),
            )
            val discovery = manager.discoverTools(remote, catalog)
            assertFalse(discovery.success)
            assertEquals(McpConnectionManager.MAX_TOOLS_LIST_PAGES, page)
            assertEquals(McpServerState.ERROR, catalog.get(remote.id)?.state)
        } finally {
            server.shutdown()
        }
    }

    // --- A4k: Permissões, histórico e integração MCP com agentes ---

    @Test
    fun a4k_granularPermissionOneShotSanitizedLogAndRevocation() {
        val manager = McpConnectionManager()
        val gate = McpPermissionGate(manager)

        gate.grantPermission("srv-1", "write_file", "proj-1", McpPermissionDecision.ALLOW_ONCE)
        assertTrue(gate.checkAndConsume("srv-1", "write_file", "proj-1", AutonomyMode.Supervised, isWriteOperation = true))
        // Segunda chamada deve ser negada pois ALLOW_ONCE foi consumido
        assertFalse(gate.checkAndConsume("srv-1", "write_file", "proj-1", AutonomyMode.Supervised, isWriteOperation = true))

        gate.grantPermission("srv-1", "delete_file", "proj-1", McpPermissionDecision.DENY)
        assertFalse(gate.checkAndConsume("srv-1", "delete_file", "proj-1", AutonomyMode.Advanced, isWriteOperation = true))

        gate.recordActivity(
            serverId = "srv-1",
            toolName = "write_file",
            projectId = "proj-1",
            decision = McpPermissionDecision.ALLOW_ONCE,
            success = true,
            durationMs = 42L,
            note = "Authorization: Bearer sk-abc123456789",
        )
        val logged = gate.activityLog.value.last()
        assertFalse(logged.sanitizedNote.contains("sk-abc123456789"))
        assertTrue(logged.sanitizedNote.contains("[REDACTED]"))

        gate.grantPermission("srv-1", "read_file", "proj-1", McpPermissionDecision.ALLOW_SESSION)
        gate.revokeServer("srv-1")
        assertFalse(gate.checkAndConsume("srv-1", "read_file", "proj-1", AutonomyMode.Supervised, isWriteOperation = false))
    }
}
