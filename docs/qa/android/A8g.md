# QA A8g — Releases, changelog e artefatos

## Resultado Geral
- **Testes simulados (`MockWebServer` / `Marco6GitHubAdvancedTest`):** `PASS`
- **Repositório GitHub real:** `NOT_RUN`

## Cenários Verificados (Simulação)
1. **Changelog local (`GitHubReleaseService.generateLocalChangelog`):**
   - Geração de rascunho Markdown local com intervalo de tags, PRs e commits.
2. **Criação de release em modo rascunho (`createRelease`):**
   - `draft = true` por padrão, exigindo `ExplicitConfirmation(confirmed = true)`.
   - Verificação de divergência caso a tag já aponte para outro commit.
3. **Verificação SHA-256 de artefatos (`downloadAndVerifyArtifact`):**
   - Sucesso quando o hash SHA-256 do payload baixado corresponde ao esperado.
   - Bloqueio (`GitHubError.PolicyViolation`) em caso de mismatch de SHA-256.

## Limitações
- Testes executados exclusivamente contra `MockWebServer` em JVM; integração com repositório GitHub real (`NOT_RUN`).

## Validação Externa Real (2026-12-18)
- **Status:** **PASS** (`RealExternalValidationTest.realGitHubApiFlowOnDisposableRepo`)
- **Evidência:** Criação de release draft real via `GitHubReleaseService.createRelease` (`v0.0.1-qa-real`) em `playertwo1/promptlens-qa-descartavel` (repositório descartável removido ao final). Nenhum token registrado.
