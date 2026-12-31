# CPC0 — Checkpoint da Fase C0 (Linha de base e divergências)

- **Data:** 2026-12-30
- **Revisão base:** `9b4bc034` (`feat/composicao-c0-c5`)
- **Veredito:** **PASS (prova local)** · Execução no destino: `NOT_RUN` · Aceite humano: `NOT_RUN`

## Evidências produzidas

| Item | Artefato | Resumo verificado |
|---|---|---|
| **C0.1 + C0.3 (catálogo)** | [casos-referencia.md](casos-referencia.md) | 7 casos congelados de composição (`C01-GD-01..03`, `C01-ED-01..04`) e 18 casos PT/EN de argumentos, dependências e controles (`C03-*`), com integração a R1/R13 e S32.1. |
| **C0.2 + C0.3 + C0.5 (Rust/Windows)** | [rust-baseline.md](rust-baseline.md) | Reprodução estática com `arquivo:linha` da falta de validação/deduplicação em `parse_skill_enhance_response`, 4 combinações do editor, lacunas de `fidelity.rs` e divergência coleta (`ecosystem.rs`) vs montagem (`command.rs`). `cargo test`: `skills::enhance` 8/8, `prompts::` 41/41, `context::` 173/174 (falha de budget de latência em debug em `secrets::zero_copy_tests`). |
| **C0.2 + C0.5 (Android/Kotlin)** | [android-baseline.md](android-baseline.md) | `SkillDynamicPromptBuilder.parseResponse` sem `.distinct()` nem validação de IDs; 4 combinações do editor (`PayloadBuilder.kt` / `ResultContent.kt`); origens existentes no Android e itens exclusivos de filesystem local classificados como `N/A`. `.\gradlew.bat :core:test`: PASS (`BUILD SUCCESSFUL`). |
| **C0.4 (E6 e R5 no Android)** | [e6-historico-android.md](e6-historico-android.md) | Preparo de R5 em `ResultContent` / `FidelityPanel` confirmado sem auto-envio. Divergência documentada entre `E6-ENXAME.md` ("somente leitura") e `SwarmRunContent`/`SwarmRoutes.kt:171-189` (ainda liga `resume`, `retry`, `answer`, `addRound` ao `SwarmEngine`). Decisão pendente sobre o histórico registrada em 3 opções (A/B/C), sem alterar comportamento. |

## Conferência dos critérios de CPC0

- Cada caso possui saída esperada antes da mudança e evidência de referência por cliente aplicável: **Sim**.
- Falhas conhecidas permanecem visíveis: **Sim**.
- Prova de montagem separada de execução externa e aceite humano: **Sim** (`Execução no destino: NOT_RUN`, `Aceite humano: NOT_RUN`).
- Decisão pendente sobre o histórico Android registrada sem alterar seu comportamento: **Sim**.
- Nenhum código-fonte alterado na Fase C0: **Sim**.
