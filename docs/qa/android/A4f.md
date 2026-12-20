# QA A4f — Biblioteca local e editor de skills

- **Versão / Escopo:** Marco 7 (`SkillStore`, `SkillModels`)
- **Ambiente:** JVM Unit Tests (`:app:testDebugUnitTest` — `Marco7SkillsMcpTest.a4f_skillCrudScopeIsolationAndEnableDisable`)

| Capacidade | Status | Evidência / Observação |
|---|---|---|
| CRUD de skills com validação de tamanho/formato | PASS | Validado em `Marco7SkillsMcpTest` |
| Isolamento por projeto vs escopo global | PASS | `listForProject` isola `proj-a` de `proj-b` |
| Habilitação/desabilitação e detecção de scripts sem execução | PASS | `detectEmbeddedScripts` marca `PARTIAL` sem executar |
| Seletor SAF real em aparelho Android | NOT_RUN | Coberto apenas por testes unitários JVM |
