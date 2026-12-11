# Etapa: V1 Standalone — PromptLens

**Estado:** Concluída em 11/12/2026 (P0–P5 aprovadas; 275 testes, 0 warnings; 1,4 MiB WS / 32,3 MiB Private idle; 45,8 ms abertura; pacote portátil pronto).

**Objetivo:** Entregar a v1 do **PromptLens** em Rust 100% nativo (GPUI + `gpui-component`) para Windows, com paridade funcional e de qualidade de prompts frente ao fork `playertwo1/orca-enhance-prompt`, rodando leve na bandeja (`<40 MB` idle, `<150 ms` abertura). **Condição de revisão/abandono do framework:** se no **CP0** o GPUI no Windows não compilar estavelmente ou estourar consistentemente o orçamento de RAM/latência após ajustar o ciclo de vida da janela, reabrir D3 antes de escrever telas.

**Decisões:** [2026-12-10-prompt-lens.md](../questionario/2026-12-10-prompt-lens.md). **Princípio:** Provar leveza e fidelidade de prompt antes de construir toda a UI.

Este arquivo é só um índice. Para trabalhar numa fase, leia apenas o documento dela.

| Fase | Resultado | Checkpoint | Estado | Documento |
|---|---|---|---|---|
| P0 | Workspace Cargo + spike GPUI no Windows validando janela híbrida, hotkey, tray, paste-back e orçamento de RAM/latência | CP0 | Concluída 10/12 | [P0 — Spike GPUI Windows](v1-standalone/P0-SPIKE-GPUI-WINDOWS.md) |
| P1 | `promptlens-core::context` portado com os 5 níveis, relevância, git, stack, regras e máscara de segredos, validado contra o fork | CP1 | Concluída 10/12 | [P1 — Motor de Contexto](v1-standalone/P1-CORE-CONTEXT-ENGINE.md) |
| P2 | Motor de prompts, regras/estruturas, CLIs de assinatura, provedores LLM + fallback, SQLite + Credential Manager + evals de qualidade | CP2 | Concluída 10/12 | [P2 — LLM, CLIs e Storage](v1-standalone/P2-LLM-CLI-FALLBACK.md) |
| P3 | UI GPUI completa (Modo Flutuante + Janela Completa, 5 abas, 16 telas Stitch, Dark + Light `#FB923C`/`#C2410C`, PT-BR + EN, anexos, histórico, undo) | CP3 | Concluída 11/12 | [P3 — UI Flutuante e Workbench](v1-standalone/P3-UI-FLOATING-AND-WORKBENCH.md) |
| P4 | Entrega Windows completa (paste-back configurável, disparar CLI em terminal externo, variáveis `{{...}}`, Sync JSON, trava 2-cliques, benchmark e pacote) | CP4 | Concluída 11/12 | [P4 — Entrega Windows e Polimento](v1-standalone/P4-WINDOWS-DELIVERY-AND-POLISH.md) |
| P5 | Quick Prompts (0 ms sem LLM): biblioteca em pastas Global/Projeto, slots fixos `1–8` (`Ctrl+1..8`) e modo Append (`Shift+Click`) | CP5 | Concluída 11/12 | [P5 — Quick Prompts e Slots 1–8](v1-standalone/P5-QUICK-PROMPTS-AND-SLOTS.md) |

## Regras da etapa
- Nenhuma fase começa sem o checkpoint (`CPn`) anterior aprovado com evidência executável.
- **CP0 é portão go/no-go de D3:** nada de construir abas completas de UI antes de provar `<40 MB` RAM em idle e `<150 ms` na abertura pelo atalho.
- Toda lógica de contexto e prompts deve ser validada contra o comportamento real do fork `playertwo1/orca-enhance-prompt` (anti-meta: zero regressão na qualidade dos prompts).
- Cada marco (`CPn`) fecha com `cargo test` verde e atualização deste índice e do `ROADMAP.md` raiz.
