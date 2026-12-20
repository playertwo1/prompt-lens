# QA A4j — Conexões remotas, autenticação e execução local

- **Versão / Escopo:** Marco 7 (`McpConnectionManager`)
- **Ambiente:** JVM Unit Tests com `MockWebServer` (`Marco7SkillsMcpTest.a4j_remoteJsonRpcRejectsInsecureHttpAndBlocksArbitraryBinary`)

| Capacidade | Status | Evidência / Observação |
|---|---|---|
| Chamada JSON-RPC 2.0 sobre OkHttp com credencial isolada | PASS | Validado via `MockWebServer` |
| Rejeição de HTTP plano inseguro (não-localhost) | PASS | Lança `McpSecurityException` |
| Bloqueio de binário local arbitrário no Android | PASS | `validateLocalExecution` bloqueia comandos fora do `TaskRuntimeCatalog` |
| Conexão HTTPS real e execução em aparelho | NOT_RUN | Sem servidor MCP remoto real |

## Validação Externa Real (2026-12-18)
- **Status:** **PASS** (`RealExternalValidationTest.realHttpsMcpServerJsonRpcAndPermissionGate`)
- **Evidência:** Servidor HTTPS/TLS temporário em `https://127.0.0.1` com certificado PKCS12 real e chamada JSON-RPC 2.0 sobre HTTPS via `McpConnectionManager.callRemoteTool`. Nenhum token registrado.
