# S32 — Prova sintética do núcleo Rust (Onda 2)

Data: 28/12/2026 · Branch: `feat/contexto-s19-s32` · Base HEAD: `1b740cbb0e12c5a5d4b7a54477e64a39145abcaa` · Versão: `0.4.1` · Plataforma: Windows (núcleo `promptlens-core`).

## Escopo verificado

- **S32.2**: módulo [`crates/promptlens-core/src/eval_lab.rs`](../../../../crates/promptlens-core/src/eval_lab.rs) exportado em [`crates/promptlens-core/src/lib.rs`](../../../../crates/promptlens-core/src/lib.rs) comparando três versões (`original`, `refinado`, `experimental`) em ordem cega determinística por caso (`blind_order_for_case` via SHA-256 de `seed + case_id`), fixando ambiente (`model`, `model_version`, parâmetros e `context_sha256`) e registrando `duration_ms`, `size_chars` e `cost_usd` (opcional).
- **S32.3**: rubrica por caso com os 7 critérios obrigatórios (`intenção`, `ordem`, `restrições`, `invenções`, `clareza`, `contexto`, `prova pedida`), exigindo pontuação completa dos 3 slots cegos antes de revelar os rótulos (`BlindCase::reveal`).
- **S32.4 / CPS32**: regra de promoção (`evaluate_promotion`) com tabela por caso, decisão explícita (`Manter` ou `Promover`), `auto_swap_blocked = true`, snapshot recuperável da versão anterior (`VersionSnapshot` + `recover_previous_version()`), bloqueio obrigatório por inversão de ordem ou requisito inventado, neutralidade de tamanho para paráfrase fiel e `functional_success = NOT_RUN` em modo sintético/textual.
- **Atalho S32 (Windows / Core)**: `ctx-comparar-prompts` adicionado em [`crates/promptlens-core/src/quick_context.rs`](../../../../crates/promptlens-core/src/quick_context.rs) com texto PT e EN exatos de [`docs/qa/contexto/atalhos.json`](../atalhos.json) e paridade verificada em [`crates/promptlens-core/src/quick.rs`](../../../../crates/promptlens-core/src/quick.rs).

## Separação de provas

- **Avaliação sintética / testes unitários Rust**: `PASS` (7 testes em `eval_lab::tests` + paridade `context_quality` + suíte completa `promptlens-core` verde).
- **Execução real da tarefa (LLM / agente destinatário)**: executada separadamente em [`modelo-real.md`](./modelo-real.md) / [`rodadas.json`](./rodadas.json) com `gpt-6-luna` (`2/3 PASS` nos checks automáticos; `3/3 rc=0`, detalhe da revisão textual em `modelo-real.md`). A prova deste arquivo (`S32-rust.md`) continua estritamente sintética no núcleo Rust.
- **Aceite humano**: `NOT_RUN`.

## Tabela por caso (CPS32 e protocolo S32)

| Caso | Critério verificado | Esperado | Observado | Qualidade textual / protocolo | Sucesso funcional |
|---|---|---|---|---|---|
| `blind-order-determinism` | Ordem cega estável por `(seed, case_id)` | Mesma permutação para o mesmo par; 3 versões presentes; variação entre casos distintos | Permutação reproduzível via SHA-256 com 3 versões distintas e >= 3 permutações em 12 casos | `PASS` (`blind_order_is_deterministic_per_seed_and_case_and_covers_all_three_versions`) | `NOT_RUN` |
| `curto-cor-layout` | Revelação estritamente pós-pontuação + métricas | Erro em pontuação incompleta ou slot duplicado; revelação só com 3 slots pontuados, preservando `duration_ms`, `size_chars`, `cost_usd` | Rejeitou 2 slots (`IncompleteBlindScoring`) e duplicata (`DuplicateBlindSlot`); revelou apenas após os 3 slots | `PASS` (`reveal_requires_all_three_blind_slots_and_rejects_duplicates`) | `NOT_RUN` |
| `rubric-7-criteria` | Cobertura da rubrica S32.3 | 7 critérios obrigatórios em ordem canônica | `intenção`, `ordem`, `restrições`, `invenções`, `clareza`, `contexto`, `prova pedida` | `PASS` (`rubric_covers_all_seven_mandatory_criteria`) | `NOT_RUN` |
| `cps32-ordem-invertida` | Inversão de ordem bloqueia promoção | Decisão `Manter`, `auto_swap_blocked = true`, motivos `OrderInversion` registrados | `PromotionDecision::Keep`, `auto_swap_blocked = true`, bloqueio explícito para `refinado` e `experimental` | `PASS` (`cps32_order_inversion_blocks_promotion`) | `NOT_RUN` |
| `cps32-requisito-inventado` | Requisito inventado bloqueia promoção | Decisão `Manter` com motivos `InventedRequirement` registrados | `PromotionDecision::Keep`, bloqueio explícito para `refinado` e `experimental` | `PASS` (`cps32_invented_requirement_blocks_promotion`) | `NOT_RUN` |
| `cps32-parafrase-fiel` | Paráfrase fiel longa (>180 chars) ou curta (<40 chars) não falha pelo tamanho + versão anterior recuperável | Nota 14/14 para ambas; decisão explícita `Promover (refinado)` com `auto_swap_blocked = true` e `previous_version` íntegro | Ambas 14/14; `PromotionDecision::Promote { candidate: Refined }`; `recover_previous_version()` devolveu snapshot exato; tabela Markdown contém `` `NOT_RUN` `` | `PASS` (`cps32_faithful_paraphrase_long_or_short_does_not_fail_by_size`) | `NOT_RUN` |
| `cps32-not-run` | Sem execução real, sucesso funcional é `NOT_RUN` | Mesmo com status preenchido na entrada, modo `SyntheticTextOnly` força `NOT_RUN` em casos, resumos e relatório | Todos os casos, resumos e o relatório registraram `FunctionalSuccessStatus::NotRun` | `PASS` (`synthetic_mode_forces_not_run_even_if_input_carries_functional_status`) | `NOT_RUN` |
| `ctx-comparar-prompts` | Paridade do atalho S32 com `atalhos.json` | Título e texto PT/EN idênticos a `atalhos.json`, sem slot fixado, sem gatilho inline, sem duplicar em restaurações | 8 atalhos em `S24/S26/S28/S32` (12 prompts no starter pack) idênticos byte a byte em PT e EN | `PASS` (`context_quality_starters_match_atalhos_json_and_preserve_user_edits`) | `NOT_RUN` |

## Comandos executados e saídas reais

### 1. Verificação de formatação (`cargo fmt --check`)

```text
> cargo fmt --check
FMT_CHECK_EXIT=0
```

### 2. Testes focados do laboratório (`eval_lab`) e paridade do atalho (`context_quality`)

```text
> cargo test --locked -p promptlens-core eval_lab -- --nocapture
running 7 tests
test eval_lab::tests::rubric_covers_all_seven_mandatory_criteria ... ok
test eval_lab::tests::blind_order_is_deterministic_per_seed_and_case_and_covers_all_three_versions ... ok
test eval_lab::tests::reveal_requires_all_three_blind_slots_and_rejects_duplicates ... ok
test eval_lab::tests::cps32_order_inversion_blocks_promotion ... ok
test eval_lab::tests::synthetic_mode_forces_not_run_even_if_input_carries_functional_status ... ok
test eval_lab::tests::cps32_invented_requirement_blocks_promotion ... ok
test eval_lab::tests::cps32_faithful_paraphrase_long_or_short_does_not_fail_by_size ... ok

test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 939 filtered out; finished in 0.00s

> cargo test --locked -p promptlens-core context_quality
running 1 test
test quick::tests::context_quality_starters_match_atalhos_json_and_preserve_user_edits ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 945 filtered out; finished in 0.00s
```

### 3. Suíte completa do núcleo (`cargo test --locked -p promptlens-core`)

```text
> cargo test --locked -p promptlens-core
test result: ok. 938 passed; 0 failed; 8 ignored; 0 measured; 0 filtered out; finished in 18.08s
Doc-tests promptlens_core
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

## Limites

- Prova estritamente sintética e determinística no núcleo Rust; não executa modelos nem agentes reais contra os prompts.
- Comparação ao vivo com a linha de base de `S32.1`, paridade Android (`android/`) e atualização de `docs/roadmap/` permanecem fora do escopo desta entrega.
