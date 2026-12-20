# QA A4h — Perfis personalizados, combinações e comandos do balão

- **Versão / Escopo:** Marco 7 (`AgentProfileStore`)
- **Ambiente:** JVM Unit Tests (`Marco7SkillsMcpTest.a4h_profilesCommandsAndAutonomyCeiling`)

| Capacidade | Status | Evidência / Observação |
|---|---|---|
| Perfis combinando modelo, esforço, skills e comandos `/` | PASS | `AgentProfileStore.create` e `findByCommand` |
| Respeito ao teto de autonomia A4a e perfil `readOnly` | PASS | `effectiveAutonomy` e `canWrite` respeitam `maxAllowedAutonomy` e `readOnly` |
| Interação visual no balão flutuante em aparelho | NOT_RUN | Coberto apenas por testes unitários JVM |
