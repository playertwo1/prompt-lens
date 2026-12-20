# QA A8h — Planejamento e especialidades do enxame

- **Status geral:** `PASS` (validação JVM automatizada) / `NOT_RUN` (validação manual em aparelho)
- **Implementação:**
  - `android/app/src/main/java/io/github/playertwo1/promptlens/swarm/SwarmModels.kt`
- **Cobertura verificada (`PASS`):**
  - `SwarmPlan`, `SwarmSlice`, `SwarmSpecialty`, `SwarmSliceState`, `SwarmDeliveryContract`, `SwarmPlanValidator`
  - Detecção de ciclos de dependência via algoritmo de Kahn e validação de escopo de escrita (`Marco8SwarmAndA9Test.A8h rejects cyclic dependency graph`)
- **Validações manuais (`NOT_RUN`):**
  - Fluxo interativo completo no aparelho com provedores reais.
