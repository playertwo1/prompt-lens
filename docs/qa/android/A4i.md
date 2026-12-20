# QA A4i — Central MCP, catálogo e importação

- **Versão / Escopo:** Marco 7 (`McpCatalogStore`)
- **Ambiente:** JVM Unit Tests (`Marco7SkillsMcpTest.a4i_mcpCatalogImportValidationAndSecretRejection`)

| Capacidade | Status | Evidência / Observação |
|---|---|---|
| Importação de JSON MCP válido e classificação de transporte | PASS | `HTTPS_REMOTE` e `LOCAL_RESTRICTED`, iniciando em `DISABLED` |
| Rejeição de JSON inválido e segredos hardcoded | PASS | Lança `McpValidationException` / `McpSecurityException` |
| Descoberta de ferramentas em servidor MCP real | NOT_RUN | Sem servidor MCP real conectado |
