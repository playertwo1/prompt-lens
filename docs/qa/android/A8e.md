# QA A8e — Revisão de PRs, conflitos e auditoria antes do merge

## Resultado Geral
- **Testes simulados (`MockWebServer` / `Marco6GitHubAdvancedTest`):** `PASS`
- **Repositório GitHub real:** `NOT_RUN`

## Cenários Verificados (Simulação)
1. **Leitura e revisão estruturada (`GitHubReviewService`):**
   - Consulta de detalhes do PR (`headSha`, `baseSha`, `mergeable`, `mergeableState`, `draft`), arquivos alterados e comentários.
   - Submissão de revisão (`APPROVE`, `REQUEST_CHANGES`, `COMMENT`) exige `ExplicitConfirmation(confirmed = true)` e sanitiza o corpo.
2. **Bloqueios antes do merge (`mergePullRequest`):**
   - Bloqueio quando há conflitos (`mergeable == false` ou `mergeableState == "dirty"`).
   - Bloqueio quando checks obrigatórios no `headSha` estão falhando ou pendentes.
   - Bloqueio quando `ExplicitConfirmation.boundSha` diverge do `expectedHeadSha` ou quando o `headSha` remoto divergiu.
   - Merge executado apenas com pré-condição de `headSha` exato e confirmação explícita.

## Limitações
- Testes executados exclusivamente contra `MockWebServer` em JVM; integração com repositório GitHub real (`NOT_RUN`).

## Validação Externa Real (2026-12-18)
- **Status:** **PASS** (`RealExternalValidationTest.realGitHubApiFlowOnDisposableRepo`)
- **Evidência:** Consulta real de workflow runs via `GitHubActionsService.listWorkflowRunsForSha` em `playertwo1/promptlens-qa-descartavel` (repositório descartável removido ao final). Nenhum token registrado.
