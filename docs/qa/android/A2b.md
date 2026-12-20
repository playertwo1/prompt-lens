# QA — Fatia A2b (Teclado opcional e substituição segura)

- **Testes unitários JVM (`Marco4IntegrationTest`)**: **PASS**
  - `a2b_ime_blocksPasswordFields`: validado bloqueio em `TYPE_TEXT_VARIATION_PASSWORD` e `TYPE_TEXT_VARIATION_WEB_PASSWORD`.
  - `a2b_ime_commitsOnlyAfterConfirmationAndUndoRestoresOriginal`: validado que `commitText` só ocorre após confirmação explícita e que `undoReplacement` restaura o texto original.
- **Validação manual em dispositivo físico (IME habilitado no sistema / editores nativos e WebView)**: **NOT_RUN**
