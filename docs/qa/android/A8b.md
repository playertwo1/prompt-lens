# QA Android — A8b (GitHub pelo celular)

- **SHA / estado:** `893702b` (working tree com implementação A8b)
- **Data:** 2026-12-18
- **Aparelho / emulador:**
  - `emulator-5554`: não estava em execução no ambiente durante a verificação (`adb devices` listou apenas o aparelho físico `RQCY10934YV`, não utilizado conforme restrição).
  - Repositório GitHub real descartável: **NOT_RUN** (sem autorização GitHub real no ambiente).

## Testes simulados executados

1. **Testes unitários JVM (`:app:testDebugUnitTest`)** — **PASS** (`GitHubFlowTest` com `MockWebServer`):
   - `1_account_separation_and_disconnect_invalidates_pending_operations`
   - `2_selective_file_fetch_and_account_repo_isolation`
   - `3_review_and_cancel_proposal_keeps_remote_intact`
   - `4_forbids_force_push_and_direct_write_to_default_branch`
   - `5_approved_push_and_single_pr_with_timeout_recovery`
   - `6_handles_revoked_rate_limit_protected_and_divergence_preserving_proposal`
2. **Suite Gradle completa:**
   - `:app:testDebugUnitTest :core:test :codex:test :app:lintDebug :app:assembleRelease :app:assembleDebug :app:assembleDebugAndroidTest` — **PASS** (`BUILD SUCCESSFUL`).
3. **Teste instrumentado (`A8bGitHubFlowTest`):**
   - Compilado em `:app:assembleDebugAndroidTest` (**PASS**).
   - Execução no emulador `emulator-5554`: **NOT_RUN** (emulador não estava aberto).

## Pendências

- Executar `A8bGitHubFlowTest` com `emulator-5554` aberto.
- Executar aceite CPA8b em repositório GitHub descartável real com conta autorizada.

## Validação Externa Real (2026-12-18)
- **Status:** **PASS** (`RealExternalValidationTest.realGitHubApiFlowOnDisposableRepo`)
- **Evidência:** Executado contra `https://api.github.com` no repositório privado descartável `playertwo1/promptlens-qa-descartavel` (branch de trabalho, commit, PR único, removido ao final e confirmado ausente via `gh repo view`). Nenhum token registrado.
