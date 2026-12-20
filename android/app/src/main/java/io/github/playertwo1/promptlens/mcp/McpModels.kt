package io.github.playertwo1.promptlens.mcp

enum class McpTransport {
    HTTPS_REMOTE,
    LOCAL_RESTRICTED,
}

enum class McpServerState {
    DISABLED,
    PAUSED,
    CONNECTED,
    ERROR,
}

data class McpToolDescriptor(
    val name: String,
    val description: String = "",
    val isWriteOperation: Boolean = false,
)

data class McpServerEntry(
    val id: String,
    val name: String,
    val transport: McpTransport,
    val endpointUrl: String? = null,
    val localCommand: String? = null,
    val origin: String = "manual",
    val state: McpServerState = McpServerState.DISABLED,
    val discoveredTools: List<McpToolDescriptor> = emptyList(),
)

data class McpCallResult(
    val success: Boolean,
    val resultJson: String? = null,
    val errorMessage: String? = null,
)

data class McpDiscoveryResult(
    val success: Boolean,
    val tools: List<McpToolDescriptor> = emptyList(),
    val errorMessage: String? = null,
)

class McpValidationException(message: String) : IllegalArgumentException(message)

class McpSecurityException(message: String) : SecurityException(message)
