package io.github.playertwo1.promptlens.codex

/**
 * Constantes do contrato. Cada valor vem da documentação oficial (URL citada em docs/qa/android/A5.md).
 * Valores marcados NAO_CONFIRMADO não estão literalmente na documentação; estão isolados aqui e são
 * listados no relatório para validação com a conta real do dono.
 */
internal object CodexContract {
    // Documentado: client_id inicial e escopos (siwc/token-sharing-open-source/sign-in e token-reference).
    const val DYNAMIC_CLIENT_ID = "dynamic_agent_client"
    const val SCOPES = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct"

    // Documentado: "set agent_name_hint to your app's actual name". O valor é do projeto.
    const val AGENT_NAME_HINT = "PromptLens"

    // Documentado: formatos aceitos de ext_agent_host_id.
    val HOST_ID_PREFIXES = listOf("urn:uuid:", "urn:ietf:params:oauth:jwk-thumbprint:", "did:key:")

    // Documentado: access 3600 s; refresh 30 dias; renovação com folga de 2 min (decisão do cliente).
    const val REFRESH_MARGIN_MS = 120_000L

    // Folga de relógio para exp e iat do id_token (decisão do cliente).
    const val CLOCK_LEEWAY_SEC = 120L

    // Documentado: códigos de erro de refresh que exigem limpar tokens e refazer OAuth.
    val REFRESH_TERMINAL_CODES = setOf(
        "invalid_grant",
        "invalid_refresh_token",
        "token_expired",
        "refresh_token_expired",
        "refresh_token_invalidated",
        "refresh_token_reused",
    )

    // Documentado: códigos estruturados de erro do Responses (errors-and-recovery).
    const val CODE_USER_NOT_ELIGIBLE = "subscription_sharing_user_not_eligible"
    const val CODE_USAGE_LIMIT = "subscription_sharing_usage_limit_exceeded"
    const val CODE_USAGE_UNAVAILABLE = "subscription_sharing_usage_unavailable"
    const val CODE_UNSUPPORTED_CAPABILITY = "subscription_sharing_unsupported_capability"
    const val CODE_ROUTE_NOT_SUPPORTED = "subscription_sharing_route_not_supported"
    const val CODE_INVALID_USER = "subscription_sharing_invalid_user"
    const val CODE_USER_UNAVAILABLE = "subscription_sharing_user_unavailable"
    const val CODE_SCOPE_NOT_AUTHORIZED = "chatpass_v2_scope_not_authorized"
    const val CODE_INVALID_AUTH_CONTEXT = "chatpass_v2_invalid_authorization_context"

    val KNOWN_PLAN_CODES = setOf(
        CODE_USER_NOT_ELIGIBLE,
        CODE_ROUTE_NOT_SUPPORTED,
        CODE_SCOPE_NOT_AUTHORIZED,
        CODE_INVALID_AUTH_CONTEXT,
    )

    // NAO_CONFIRMADO: nomes de eventos de streaming. A documentação cita response.completed,
    // response.output_text.delta, response.failed, response.incomplete e error.
    const val EVENT_CREATED = "response.created"
    const val EVENT_TEXT_DELTA = "response.output_text.delta"
    const val EVENT_ITEM_DONE = "response.output_item.done"
    const val EVENT_COMPLETED = "response.completed"
    const val EVENT_FAILED = "response.failed"
    const val EVENT_INCOMPLETE = "response.incomplete"
    const val EVENT_ERROR = "error"

    // NAO_CONFIRMADO: formato de conteúdo de mensagens, de ferramentas e de reasoning no corpo.
    const val FIELD_REASONING = "reasoning"
    const val TOOL_TYPE_FUNCTION = "function"

    // Documentado: {"type":"namespace","name","description","tools":[...]} no nível superior de tools.
    // NAO_CONFIRMADO: strict dentro do namespace e o campo namespace nos itens function_call de resposta.
    const val TOOL_TYPE_NAMESPACE = "namespace"
    const val FIELD_NAMESPACE = "namespace"
    const val NAMESPACE_DESCRIPTION = "Ferramentas do aplicativo PromptLens"

    // NAO_CONFIRMADO: nome do claim de workspace no id_token. A documentação não o descreve,
    // então o hash da conta usa um valor vazio (o client já é vinculado ao workspace).
    const val WORKSPACE_CLAIM_VALUE = ""

    // NAO_CONFIRMADO: cabeçalho Retry-After não aparece na documentação. Usado se o servidor enviar.
    const val RETRY_AFTER_HEADER = "Retry-After"

    // NAO_CONFIRMADO: limites de tamanho são decisões do cliente.
    const val MAX_TOKEN_RESPONSE_BYTES = 1L shl 20
    const val MAX_STREAM_BYTES = 64L shl 20
    const val MAX_SSE_LINE_BYTES = 512 * 1024
    const val MAX_SSE_EVENT_BYTES = 1 shl 20
    const val MAX_JWKS_BYTES = 256L * 1024
}
