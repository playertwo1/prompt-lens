# QA A8k — Painel do enxame e controles pelo balão

- **Status geral:** `PASS` (validação JVM automatizada) / `NOT_RUN` (validação manual em aparelho)
- **Implementação:**
  - `android/app/src/main/java/io/github/playertwo1/promptlens/swarm/SwarmPanelState.kt`
  - `android/app/src/main/java/io/github/playertwo1/promptlens/ui/swarm/SwarmPanelCard.kt`
- **Cobertura verificada (`PASS`):**
  - `SwarmPanelState`, `SwarmControlCoordinator` e `SwarmPanelCard`
  - Cancelamento imediato de fatias pendentes via `cancelAll()` (`Marco8SwarmAndA9Test.A8k and A9 cancelAll stops pending slices immediately`)
- **Validações manuais (`NOT_RUN`):**
  - Rotação, fonte ampliada, TalkBack e interação pelo balão em aparelho físico.
