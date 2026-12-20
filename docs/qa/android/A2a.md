# QA — Fatia A2a (Seleção, compartilhamento e balão)

- **Testes unitários JVM (`Marco4IntegrationTest`)**: **PASS**
  - `a2a_processText_editableAllowsReplaceOnlyAfterConfirmation`: validado que `ACTION_PROCESS_TEXT` editável só retorna `ProcessTextOutcome.Replace` após confirmação explícita.
  - `a2a_processText_readOnlyAndMissingExtraBlockReplace`: validado que `EXTRA_PROCESS_TEXT_READONLY = true` ou ausente bloqueia substituição.
- **Validação manual em dispositivo físico (menu de seleção externo / `ProcessTextActivity`)**: **NOT_RUN**
