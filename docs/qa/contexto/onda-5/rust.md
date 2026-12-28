# Onda 5 (S23, S31) — Prova sintética do núcleo Rust

Data: 28/12/2026 · Branch: `feat/contexto-s19-s32` · Base HEAD: `2c9dae41036c54be3234d04a568071e88dc62550` · Versão: `0.4.1` · Plataforma: Windows (núcleo `promptlens-core`).

## Escopo verificado

- **S23 (`context_routine.rs`)**: módulo [`crates/promptlens-core/src/context_routine.rs`](../../../../crates/promptlens-core/src/context_routine.rs) exportado em [`crates/promptlens-core/src/lib.rs`](../../../../crates/promptlens-core/src/lib.rs). Conversão de processo em linguagem natural ou estruturada em prévia de rotina editável (etapas, responsáveis, campos de entrada, saídas e verificações), separando regras fixas de parâmetros por execução; reordenação e revisão de dependências antes de salvar com detecção de ciclos e campos sem produtor (entrada ausente); geração de instruções textuais individuais ou para enxame sem disparar agentes (`text_only = true`, `agents_dispatched = 0`); cancelamento sem gravação (`saved = false`); serialização e reabertura preservando campos e responsáveis; conversão para o contrato S17 (`to_s17_routine_spec`) e preservação da condição de S18 (`project_variant_allowed = false`).
- **S31 (`context_retrospective.rs`)**: módulo [`crates/promptlens-core/src/context_retrospective.rs`](../../../../crates/promptlens-core/src/context_retrospective.rs) exportado em `lib.rs`. Vínculo rastreável de decisões revistas, retrabalho, custos disponíveis e falhas detectadas a eventos documentados; separação explícita entre circunstância local/temporária (`local_circumstances`) e sugestão reutilizável (`reusable_suggestions`); preparação da diferença de prompt/procedimento (`TextDiff`) e caso de regressão compatível com S32 (`S32RegressionCase` usando `RubricCriterion`); decisão explícita obrigatória (`Accept` / `Reject`) antes de incorporar (`auto_applied = false`, `requires_explicit_decision = true`), conservando memória, preferências e prompts originais idênticos em caso de rejeição.
- **Atalhos da Onda 5 (`quick_context.rs` e `quick.rs`)**: inclusão dos 2 atalhos finais (`ctx-rotina` de S23 e `ctx-retrospectiva` de S31) de [`docs/qa/contexto/atalhos.json`](../atalhos.json) em [`crates/promptlens-core/src/quick_context.rs`](../../../../crates/promptlens-core/src/quick_context.rs) (pasta `context-quality`, sem `pin_slot` nem `trigger`), totalizando **25 atalhos** em `context-quality` (100% dos 25 atalhos de `atalhos.json`) e **29 prompts** no starter pack, com paridade validada em [`crates/promptlens-core/src/quick.rs`](../../../../crates/promptlens-core/src/quick.rs) para todas as 14 fatias (`S19`–`S32`).

## Separação de provas

- **Avaliação sintética / testes unitários Rust**: `PASS` (4 novos testes em `context_routine` e `context_retrospective` + paridade completa `S19`–`S32` em `quick.rs` + suíte completa `promptlens-core` verde: `961 passed; 0 failed; 8 ignored` + `1 passed` doc-test).
- **Piloto de variante por projeto em S23 (condição S18)**: `NOT_RUN` (mantido `project_variant_allowed = false`; bloqueia apenas o aceite de variante exclusiva por projeto até piloto em dois projetos reais).
- **Execução real (LLM / agente destinatário)**: executada separadamente em [`modelo-real.md`](./modelo-real.md) / [`rodadas.json`](./rodadas.json) com `gpt-6-luna` (`2/2 PASS`, cobrindo `ctx-rotina` e `ctx-retrospectiva`). Fluxo completo de UI, emulador/TalkBack, piloto S23/S18 e aceite humano permanecem `NOT_RUN`.
- **Aceite humano**: `NOT_RUN`.

## Tabela por caso (CPS23, CPS31 e atalhos)

| Caso | Critério verificado | Esperado | Observado | Avaliação sintética | Execução real | Aceite humano |
|---|---|---|---|---|---|---|
| `CPS23-fluxo` | Converter `pesquisar -> planejar -> revisar`; mover `revisar` antes de `planejar`; cancelar; restaurar ordem, salvar e reabrir | Apontar entrada ausente `plano` produzida depois por `planejar` ao reordenar; cancelar não salva e não dispara agentes; restaurar ordem, salvar e reabrir preserva campos e responsáveis | `MissingInput { step_id: "revisar", field: "plano", produced_later_by: Some("planejar") }` detectado; `Save` rejeitado e `Cancel` retorna `saved = false, agents_dispatched = 0`; após restaurar, `reopen_saved_routine` retorna rotina idêntica (`pesquisador`, `planejador`, `revisor`, `plano`, `parecer`, regras fixas e parâmetros) e compila para S17 | `PASS` (`cps23_convert_reorder_missing_input_restore_save_reopen_and_cancel`) | `NOT_RUN` | `NOT_RUN` |
| `S23-ciclo-instrucoes` | Detectar ciclo entre etapas (`etapa-a <-> etapa-b`) e gerar instruções individuais e para enxame | Apontar `DependencyIssue::Cycle`; instruções geradas apenas em texto com `agents_dispatched = 0` | `Cycle` detectado com 3 nós fechando o ciclo; `Individual` gera 1 instrução consolidada e `Swarm` gera 3 fatias por responsável, ambos com `text_only = true` e `agents_dispatched = 0` | `PASS` (`s23_detects_cycles_and_generates_individual_and_swarm_instructions_without_dispatch`) | `NOT_RUN` | `NOT_RUN` |
| `S23-piloto-variante` | Piloto com duas variantes em projetos reais (condição S18) | Bloquear criação automática de variante exclusiva por projeto até comprovação em piloto real | `project_variant_allowed = false` preservado na prévia e na rotina salva | `NOT_RUN` (piloto real pendente) | `NOT_RUN` | `NOT_RUN` |
| `CPS31-ambiguidade-indisponibilidade` | Histórico com instrução ambígua + indisponibilidade temporária (HTTP 503) + decisão revista e custos disponíveis; rejeitar proposta | Rastrear eventos e custos; propor esclarecimento (diff + caso de regressão S32) só para a ambiguidade sem transformar a indisponibilidade em regra; rejeitar conserva memória, preferências e prompts idênticos | `auto_applied = false`, `requires_explicit_decision = true`; `local_circumstances` contém `evt-outage-2`; `reusable_suggestions` contém apenas `sug-evt-ambig-1` com diff e `reg-evt-ambig-1` (`RubricCriterion::Clarity`); ao rejeitar, `unchanged = true` e `after == before` | `PASS` (`cps31_ambiguous_instruction_vs_transient_outage_and_reject_keeps_state_identical`) | `NOT_RUN` | `NOT_RUN` |
| `S31-aceite-explicito` | Sem decisão nada muda; com `Accept` explícito atualiza apenas o prompt alvo preservando `before` para reversão | Sem decisão: `unchanged = true`; com `Accept`: apenas `ctx-revisar` muda, `preferences` e `memory_rules` intactos, `before` preservado | Sem decisão `pending_ids = ["sug-evt-rework-1"]` e `unchanged = true`; com `Accept`, `after.prompts["ctx-revisar"]` atualizado, `preferences`/`memory_rules` intactos e `before == initial_state` | `PASS` (`s31_explicit_accept_updates_only_target_and_preserves_before_snapshot_for_undo`) | `NOT_RUN` | `NOT_RUN` |
| `Onda5-atalhos` | Paridade completa dos 25 atalhos (`S19`–`S32`) com `atalhos.json` | Títulos e textos PT/EN idênticos byte a byte, pasta `context-quality`, sem `pin_slot` nem `trigger`, 29 prompts no starter pack | Todos os 25 atalhos de `atalhos.json` conferidos em PT e EN; 29 prompts no starter pack e mesclagem idempotente (30 com 1 item do usuário) preservando edições e slots | `PASS` (`context_quality_starters_match_atalhos_json_and_preserve_user_edits`, `starter_pack_is_localized_deterministic_pinned_and_fast`, `merge_starter_pack_is_idempotent_and_preserves_user_slots`) | `NOT_RUN` | `NOT_RUN` |

## Comandos executados e saídas reais

### 1. Verificação de formatação (`cargo fmt --check`)

```text
> cargo fmt --check
FMT_CHECK_EXIT=0
```

### 2. Testes focados da Onda 5 (`S23`, `S31` e atalhos `context_quality`)

```text
> cargo test --locked -p promptlens-core context_routine -- --nocapture
running 2 tests
test context_routine::tests::s23_detects_cycles_and_generates_individual_and_swarm_instructions_without_dispatch ... ok
test context_routine::tests::cps23_convert_reorder_missing_input_restore_save_reopen_and_cancel ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 967 filtered out; finished in 0.00s

> cargo test --locked -p promptlens-core context_retrospective -- --nocapture
running 2 tests
test context_retrospective::tests::s31_explicit_accept_updates_only_target_and_preserves_before_snapshot_for_undo ... ok
test context_retrospective::tests::cps31_ambiguous_instruction_vs_transient_outage_and_reject_keeps_state_identical ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 967 filtered out; finished in 0.00s

> cargo test --locked -p promptlens-core context_quality -- --nocapture
running 1 test
test quick::tests::context_quality_starters_match_atalhos_json_and_preserve_user_edits ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 968 filtered out; finished in 0.01s
```

### 3. Suíte completa do núcleo (`cargo test --locked -p promptlens-core`)

```text
> cargo test --locked -p promptlens-core
test result: ok. 961 passed; 0 failed; 8 ignored; 0 measured; 0 filtered out; finished in 20.80s
Doc-tests promptlens_core
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

## Limites

- Prova estritamente sintética e determinística no núcleo Rust (`promptlens-core`); não executa provedores reais, sessões externas, piloto de variante por projeto em S23, emulador/UI nem aceite humano (`NOT_RUN`).
- Camada Android (`android/`) e fichas do roadmap (`docs/roadmap/`) permaneceram intactas conforme escopo da entrega.
