# CPC2 — Checkpoint da Fase C2 (Descoberta e argumentos preservados)

- **Data:** 2026-12-30
- **Commit integrado:** `7b2906f2` (mesclado em `feat/composicao-c0-c5`)
- **Veredito:** **PASS (prova local)** · Execução no destino: `NOT_RUN` · Aceite humano: `NOT_RUN`

## Evidências por cliente

| Cliente | Artefato | Validação executada |
|---|---|---|
| **Windows / Rust** | [rust-c2.md](rust-c2.md) | `cargo test -p promptlens-core --lib prompts::` (44/44), `fidelity` (5/5), `context::ecosystem` (5/5), `c2_gather_and_assemble_agree_on_unique_alias_and_report_collision` (PASS), `cargo check --workspace` (exit 0), `exportar_fixtures` (sincronizou `docs/qa/android/fixtures/prompts.json`). |
| **Android / Kotlin** | [android-c2.md](android-c2.md) | `.\gradlew.bat :core:test` (BUILD SUCCESSFUL, 100% PASS incluindo `FixtureRunnerTest` pós-sincronização de `BasePrompt.kt` e 11 novos testes em `CommandResolutionC2Test.kt`). C2.2 (filesystem local/monorepo) classificado como `N/A` conforme C0.5. |

## Critérios de CPC2 conferidos

- Mesma entrada nunca seleciona corpos diferentes entre coleta (`ecosystem.rs`) e montagem (`command.rs` / `Command.kt`): **PASS**.
- Precedência exata antes de alias único (`- _ :` ↔ `.`) e colisões sem desempate silencioso (origens expostas): **PASS** (Rust e Android).
- Subpastas aninhadas de `SKILL.md`, 3 exemplos de `presentation`, `name: time-agent-pkt` em frontmatter e segunda raiz `agent-teams` sem misturar escopos: **PASS** (Rust; `N/A` Android).
- Argumentos com espaço/aspas (`"Q4 final.csv" json`), ordem, troca explícita de prefixo de enxame e fidelidade de condicionais/exceção/autorização prévia sem penalizar pedidos curtos de uma linha: **PASS** (Rust e Android, com `base.txt` == `BasePrompt.kt` == `prompts.json` byte a byte).
- Nenhum comando é executado ao ser descoberto: **PASS**.
