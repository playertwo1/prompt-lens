# Revalidação V1 Standalone (P0–P5) — PromptLens

- **Data:** 2026-12-18
- **Commit (SHA):** `893702bd154b684c7f299fdc3dec710001265261`
- **Branch:** `main`
- **Ambiente:** Windows (MSVC)
- **Toolchain:** `rustc 1.100.1 (20ddd0171 2026-11-25)` / `cargo 1.100.1 (3acc79c0c 2026-11-05)`

## Estado das Fases (P0–P5)

| Fase | Checkpoint | Estado | Evidência |
|---|---|---|---|
| P0 — Spike GPUI Windows | CP0 | PASS | `docs/roadmap/v1-standalone/P0-SPIKE-GPUI-WINDOWS.md` presente; `promptlens-app` compila em debug/release e passa 252 testes unitários (2 ignorados). |
| P1 — Motor de Contexto | CP1 | PASS | `docs/roadmap/v1-standalone/P1-CORE-CONTEXT-ENGINE.md` presente; `promptlens-core` passa 446 testes unitários (6 ignorados) e 1 doctest. |
| P2 — LLM, CLIs e Storage | CP2 | PASS | `docs/roadmap/v1-standalone/P2-LLM-CLI-FALLBACK.md` presente; `promptlens-core` e `avaliar` (`cargo run --locked -p promptlens-core --example avaliar`) executam offline com saída `A | pt`, `A | en`, `B | pt`, `B | en` (4/4 casos). |
| P3 — UI Flutuante e Workbench | CP3 | PASS | `docs/roadmap/v1-standalone/P3-UI-FLOATING-AND-WORKBENCH.md` presente; suíte `promptlens-app` (252 passed) e `cargo clippy --workspace --all-targets --locked -- -D warnings` sem avisos. |
| P4 — Entrega Windows e Polimento | CP4 | PASS | `docs/roadmap/v1-standalone/P4-WINDOWS-DELIVERY-AND-POLISH.md` presente; `promptlens-platform` passa 86 testes unitários (2 ignorados) e `cargo build --release --locked` conclui com sucesso. |
| P5 — Quick Prompts e Slots 1–8 | CP5 | PASS | `docs/roadmap/v1-standalone/P5-QUICK-PROMPTS-AND-SLOTS.md` presente; testes `quick_and_folder_edit_dirty_checks` e demais testes de `promptlens-app` passam na suíte do workspace. |

## Comandos Executados

| Comando | Código de saída | Contagem / Resultado | Avisos relevantes |
|---|---|---|---|
| `cargo fmt --all -- --check` | `0` | Formatação conforme `rustfmt.toml` | Nenhum |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | `0` | Workspace limpo (`-D warnings`) | Nenhum |
| `cargo test --workspace --locked` | `0` | `promptlens-app`: 252 passed, 0 failed, 2 ignored<br>`promptlens-core`: 446 passed, 0 failed, 6 ignored<br>`promptlens-platform`: 86 passed, 0 failed, 2 ignored<br>Doc-tests `promptlens_core`: 1 passed<br>Doc-tests `promptlens_platform`: 0 tests<br>**Total:** 785 passed, 0 failed, 10 ignored | Testes ignorados são os testes de sistema/registro marcados com `#[ignore]` |
| `cargo test --locked -p promptlens-core --examples` | `0` | `avaliar.rs`: 1 passed (`detects_lost_requirements`); `exportar_fixtures.rs`: 0 tests | Nenhum |
| `cargo run --locked -p promptlens-core --example avaliar` | `0` | 4 cenários offline (`A \| pt`, `A \| en`, `B \| pt`, `B \| en`) com `arquivo true \| restrição true \| idioma true \| seções true` | Nenhum |
| `cargo build --release --locked` | `0` | Binário release compilado com sucesso | Nenhum |

## Pendências / Testes Manuais

- Testes manuais interativos de GUI no Windows (abertura por hotkey global, bandeja do sistema, paste-back em janelas externas, foco/navegação visual nas abas, modos Dark/Light e disparo de CLI em terminal externo) não foram executados nesta revalidação automatizada.
