# QA A8f — Actions, notificações e acompanhamento

## Resultado Geral
- **Testes simulados (`MockWebServer` / `Marco6GitHubAdvancedTest`):** `PASS`
- **Repositório GitHub real:** `NOT_RUN`

## Cenários Verificados (Simulação)
1. **Workflow runs e check suites por SHA (`GitHubActionsService`):**
   - `listWorkflowRunsForSha` filtra estritamente pelo `headSha` exato, evitando atribuir sucesso de outro commit à revisão atual.
2. **Logs sanitizados de falha (`fetchSanitizedFailureLog`):**
   - Extração limitada de linhas finais do log com mascaramento de tokens (`Bearer`, `ghp_`, `github_pat_`, `AKIA`).
3. **Notificações (`listNotifications`):**
   - Listagem filtrável por repositório e associada à conta autenticada.
4. **Confirmação explícita para re-run (`rerunWorkflow`):**
   - Bloqueio com `GitHubError.PolicyViolation` quando `ExplicitConfirmation(confirmed = false)`.

## Limitações
- Testes executados exclusivamente contra `MockWebServer` em JVM; integração com repositório GitHub real (`NOT_RUN`).
