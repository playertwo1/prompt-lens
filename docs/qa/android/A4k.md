# QA A4k — Permissões, histórico e integração MCP com agentes

- **Versão / Escopo:** Marco 7 (`McpPermissionGate`)
- **Ambiente:** JVM Unit Tests (`Marco7SkillsMcpTest.a4k_granularPermissionOneShotSanitizedLogAndRevocation`)

| Capacidade | Status | Evidência / Observação |
|---|---|---|
| Permissão granular (`ALLOW_ONCE` one-shot, `DENY`) | PASS | `ALLOW_ONCE` consumido na 1ª chamada; `DENY` bloqueia |
| Log de atividade sanitizado sem tokens | PASS | `Bearer ...` e prefixos de token são redigidos |
| Revogação imediata cancelando chamadas em curso | PASS | `revokeServer` limpa concessões e cancela chamadas |
| Integração ponta a ponta com servidor MCP real | NOT_RUN | Sem servidor MCP real conectado |

## Validação Externa Real (2026-12-18)
- **Status:** **PASS** (`RealExternalValidationTest.realHttpsMcpServerJsonRpcAndPermissionGate`)
- **Evidência:** `McpPermissionGate` validado com `ALLOW_ONCE` sobre HTTPS real, bloqueio na 2ª chamada após consumo do one-shot e `activityLog` sanitizado sem vazar o token Bearer.
