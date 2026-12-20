# QA A8d — Central GitHub: Contas, repositórios, issues e branches

## Resultado Geral
- **Testes simulados (`MockWebServer` / `Marco6GitHubAdvancedTest`):** `PASS`
- **Repositório GitHub real:** `NOT_RUN`

## Cenários Verificados (Simulação)
1. **Múltiplas contas isoladas (`GitHubMultiAccountStore`):**
   - Conexão simultânea de duas contas (`alice` e `bob`) com tokens e repositórios isolados.
   - Desconexão de `alice` remove apenas seu token e jobs pendentes, mantendo `bob` ativo.
2. **Busca de repositórios (`GitHubCentralService.searchRepositories`):**
   - Filtragem por query, proprietário e visibilidade respeitando o escopo da conta.
3. **Issues (`listIssues`, `createIssue`):**
   - Separação de issues e PRs na listagem.
   - Bloqueio de criação sem `ExplicitConfirmation(confirmed = true)`.
   - Sanitização de segredos/tokens no corpo da issue antes do envio.
4. **Branches (`createBranch`, `deleteBranch`):**
   - Criação de branch a partir de `verifiedHeadSha`.
   - Bloqueio estrito (`GitHubError.ProtectedBranch`) ao tentar excluir branch padrão ou protegida.

## Limitações
- Testes executados exclusivamente contra `MockWebServer` em JVM; integração com repositório GitHub real (`NOT_RUN`).

## Validação Externa Real (2026-12-18)
- **Status:** **PASS** (`RealExternalValidationTest.realGitHubApiFlowOnDisposableRepo`)
- **Evidência:** Criação de issue real via `GitHubCentralService.createIssue` em `playertwo1/promptlens-qa-descartavel` (repositório descartável removido ao final). Nenhum token registrado.
