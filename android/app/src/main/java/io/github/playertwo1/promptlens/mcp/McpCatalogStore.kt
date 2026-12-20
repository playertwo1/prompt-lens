package io.github.playertwo1.promptlens.mcp

import java.util.UUID
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * Catálogo central de servidores MCP (A4i).
 * Valida JSON na importação, rejeita segredos hardcoded e inicia servidores desativados.
 */
class McpCatalogStore {
    private val _servers = MutableStateFlow<List<McpServerEntry>>(emptyList())
    val servers: StateFlow<List<McpServerEntry>> = _servers.asStateFlow()

    private val json = Json { ignoreUnknownKeys = true }

    fun importFromJson(jsonText: String): List<McpServerEntry> {
        val root = try {
            json.parseToJsonElement(jsonText).jsonObject
        } catch (e: Exception) {
            throw McpValidationException("JSON de catálogo MCP inválido: ${e.message}")
        }

        val mcpServers = root["mcpServers"]?.jsonObject
            ?: throw McpValidationException("Objeto 'mcpServers' ausente no JSON.")

        val imported = mutableListOf<McpServerEntry>()
        for ((name, value) in mcpServers) {
            val obj = value.jsonObject
            rejectHardcodedSecrets(name, obj)

            val url = obj["url"]?.jsonPrimitive?.content?.trim()
            val command = obj["command"]?.jsonPrimitive?.content?.trim()

            val transport = when {
                !url.isNullOrEmpty() -> McpTransport.HTTPS_REMOTE
                !command.isNullOrEmpty() -> McpTransport.LOCAL_RESTRICTED
                else -> throw McpValidationException("Servidor '$name' precisa de 'url' ou 'command'.")
            }

            val entry = McpServerEntry(
                id = UUID.randomUUID().toString(),
                name = name.trim(),
                transport = transport,
                endpointUrl = url,
                localCommand = command,
                origin = "json-import",
                state = McpServerState.DISABLED,
            )
            imported.add(entry)
        }

        _servers.update { current ->
            val existingNames = current.map { it.name.lowercase() }.toSet()
            val duplicates = imported.filter { it.name.lowercase() in existingNames }
            if (duplicates.isNotEmpty()) {
                throw McpValidationException("Servidor(es) duplicado(s): ${duplicates.joinToString { it.name }}")
            }
            current + imported
        }
        return imported
    }

    fun registerManual(
        name: String,
        transport: McpTransport,
        endpointUrl: String? = null,
        localCommand: String? = null,
        id: String = UUID.randomUUID().toString(),
    ): McpServerEntry {
        if (name.isBlank()) throw McpValidationException("Nome do servidor MCP não pode ser vazio.")
        val entry = McpServerEntry(
            id = id,
            name = name.trim(),
            transport = transport,
            endpointUrl = endpointUrl?.trim(),
            localCommand = localCommand?.trim(),
            origin = "manual",
            state = McpServerState.DISABLED,
        )
        _servers.update { it + entry }
        return entry
    }

    fun get(id: String): McpServerEntry? = _servers.value.firstOrNull { it.id == id }

    fun listAll(): List<McpServerEntry> = _servers.value

    fun setState(id: String, state: McpServerState): McpServerEntry {
        val existing = get(id) ?: throw McpValidationException("Servidor MCP '$id' não encontrado.")
        val updated = existing.copy(state = state)
        _servers.update { list -> list.map { if (it.id == id) updated else it } }
        return updated
    }

    fun updateDiscoveredTools(
        id: String,
        tools: List<McpToolDescriptor>,
        state: McpServerState = McpServerState.CONNECTED,
    ): McpServerEntry {
        val existing = get(id) ?: throw McpValidationException("Servidor MCP '$id' não encontrado.")
        val updated = existing.copy(
            discoveredTools = tools,
            state = state,
        )
        _servers.update { list -> list.map { if (it.id == id) updated else it } }
        return updated
    }

    fun delete(id: String): Boolean {
        var removed = false
        _servers.update { list ->
            list.filterNot {
                if (it.id == id) {
                    removed = true
                    true
                } else {
                    false
                }
            }
        }
        return removed
    }

    private fun rejectHardcodedSecrets(serverName: String, obj: JsonObject) {
        val sensitiveKeys = setOf("token", "apikey", "api_key", "secret", "password", "authorization")
        for ((k, v) in obj) {
            if (k.lowercase() in sensitiveKeys) {
                throw McpSecurityException("Segredo hardcoded detectado em '$serverName.$k'.")
            }
            if (k == "env" || k == "headers") {
                val nested = runCatching { v.jsonObject }.getOrNull() ?: continue
                for ((nk, nv) in nested) {
                    val rawVal = runCatching { nv.jsonPrimitive.content }.getOrNull().orEmpty()
                    if (looksLikeSecret(nk, rawVal)) {
                        throw McpSecurityException("Segredo hardcoded detectado em '$serverName.$k.$nk'.")
                    }
                }
            }
        }
    }

    private fun looksLikeSecret(key: String, value: String): Boolean {
        if (value.isBlank() || value.startsWith("\${") || value.startsWith("<")) return false
        val lowerKey = key.lowercase()
        val keyIsSensitive = lowerKey.contains("token") ||
            lowerKey.contains("secret") ||
            lowerKey.contains("key") ||
            lowerKey.contains("auth") ||
            lowerKey.contains("pass")
        val valueIsToken = value.startsWith("sk-") ||
            value.startsWith("ghp_") ||
            value.startsWith("Bearer ", ignoreCase = true)
        return keyIsSensitive || valueIsToken
    }
}
