# Onda 4 (S25, S27, S29, S30) — Prova sintética do núcleo Rust

Data: 28/12/2026 · Branch: `feat/contexto-s19-s32` · Base HEAD: `f0189b02f91ef171fc6d464068b60533e9029480` · Versão: `0.4.1` · Plataforma: Windows (núcleo `promptlens-core`).

## Escopo verificado

- **S25 (`context_arch.rs`)**: módulo [`crates/promptlens-core/src/context_arch.rs`](../../../../crates/promptlens-core/src/context_arch.rs) exportado em [`crates/promptlens-core/src/lib.rs`](../../../../crates/promptlens-core/src/lib.rs). Avaliação técnica estritamente somente leitura sem iniciar refatoração (`read_only = true`, `refactoring_started = false`): rastreio de componentes, chamadas, contratos e candidatos de reuso com caminhos e revisões verificáveis; comparação explícita das 6 dimensões (`coupling`, `compatibility`, `maintenance_cost`, `performance`, `migration`, `rollback`); vínculo de riscos a consequência, teste de confirmação e decisão (`Keep`, `Adjust`, `Defer`); detecção de componente reutilizável + migração evitável e explicação explícita do limite do reuso diante de requisito incompatível.
- **S27 (`context_premortem.rs`)**: módulo [`crates/promptlens-core/src/context_premortem.rs`](../../../../crates/promptlens-core/src/context_premortem.rs) exportado em `lib.rs`. Extração de critérios de sucesso e dependências externas; riscos plausíveis (`Usage`, `Integration`, `Maintenance`) vinculados a sinal precoce, impacto e plausibilidade qualitativos (zero probabilidade numérica inventada), separando `Fact { source }` de `Hypothesis`; ordenação por impacto e plausibilidade; associação de teste de verificação, prevenção no escopo e passo de recuperação; remoção automática de riscos cuja dependência saiu do plano; encaminhamento de defeitos já observados para S14 (`routed_to_s14_defects`); e validação de comparação de hipóteses com observação discriminante (requisito de preparação S14/R9).
- **S29 (`context_journey_qa.rs`)**: módulo [`crates/promptlens-core/src/context_journey_qa.rs`](../../../../crates/promptlens-core/src/context_journey_qa.rs) exportado em `lib.rs`. Mapeamento de jornadas ponta a ponta (`Entry`, `Transition`, `Output`, `ReturnToOrigin`, `EmptyInput`, `Cancel`, `Interruption`) com dados descartáveis; separação explícita entre roteiro (`JourneyScript`) e observações importadas (`ImportedObservation`); confronto por passo e plataforma (`Android`, `Windows`) registrando ambiente, esperado, observado e estado (`Pass`, `Fail`, `NotRun`); sem criação de executor (`executor_created = false`) e sem aprovação apenas por roteiro/compilação.
- **S30 (`context_readiness.rs`)**: módulo [`crates/promptlens-core/src/context_readiness.rs`](../../../../crates/promptlens-core/src/context_readiness.rs) exportado em `lib.rs`. Vínculo de requisitos e revisão a mudanças, provas obrigatórias, documentação e compatibilidade; classificação na ordem exata `Blocked`, `InsufficientEvidence`, `ReadyWithCaveats`, `Ready`; avaliação do plano de reversão (ponto de restauração, dados a preservar, ação autorizada e verificação pós-retorno, sinalizando `RollbackStatus::Unknown` quando faltar dado essencial sem inventar passos); estritamente somente leitura com zero ação externa (`external_actions_executed = 0`).
- **Atalhos da Onda 4 (`quick_context.rs` e `quick.rs`)**: inclusão dos 5 atalhos de S25, S27, S29 e S30 de [`docs/qa/contexto/atalhos.json`](../atalhos.json) em [`crates/promptlens-core/src/quick_context.rs`](../../../../crates/promptlens-core/src/quick_context.rs) (pasta `context-quality`, sem `pin_slot` nem `trigger`), totalizando 23 atalhos em `context-quality` e 27 prompts no starter pack, com paridade validada em [`crates/promptlens-core/src/quick.rs`](../../../../crates/promptlens-core/src/quick.rs) para todas as 12 fatias implementadas (`S24`, `S26`, `S28`, `S32`, `S19`, `S20`, `S21`, `S22`, `S25`, `S27`, `S29`, `S30`).

## Separação de provas

- **Avaliação sintética / testes unitários Rust**: `PASS` (8 novos testes em `context_arch`, `context_premortem`, `context_journey_qa` e `context_readiness` + paridade `context_quality` atualizada + suíte completa `promptlens-core` verde: `957 passed; 0 failed; 8 ignored` + `1 passed` doc-test).
- **Execução real (LLM / agente destinatário)**: executada separadamente em [`modelo-real.md`](./modelo-real.md) / [`rodadas.json`](./rodadas.json) com `gpt-6-luna` (`4/5 PASS` nos checks automáticos; `5/5 rc=0`, incluindo `s25_revisar_arquitetura_reuso` em repositório temporário inalterado). Fluxo completo de UI, emulador/TalkBack e aceite humano permanecem `NOT_RUN`.
- **Aceite humano**: `NOT_RUN`.

## Tabela por caso (CPS25, CPS27, CPS29, CPS30 e atalhos)

| Caso | Critério verificado | Esperado | Observado | Avaliação sintética | Execução real | Aceite humano |
|---|---|---|---|---|---|---|
| `CPS25-reuso` | Propor segundo armazenamento onde já existe um compatível (`LocalStorage`) | Identificar componente reutilizável com caminho verificável, apontar migração evitável, comparar 6 dimensões e manter `refactoring_started = false` | `reusable = true` em `crates/promptlens-core/src/storage/mod.rs` (`rev-300`), 1 migração evitável, 6 dimensões comparadas, 2 riscos com consequência/teste/decisão, `recommended_decision = Defer` | `PASS` (`cps25_proposing_second_storage_identifies_reusable_component_and_avoidable_migration`) | `NOT_RUN` | `NOT_RUN` |
| `CPS25-limite` | Propor armazenamento com requisito incompatível (`multi-region-replication`) | Explicar limite do reuso citando requisito e restrição (`local-only-no-network`), sem marcar migração como evitável | `reusable = false`, `avoidable_migrations = []`, `reuse_limits` explica ausência de `multi-region-replication` e restrição `local-only-no-network`, `recommended_decision = Adjust` | `PASS` (`cps25_incompatible_requirement_explains_reuse_limit`) | `NOT_RUN` | `NOT_RUN` |
| `CPS27-rede` | Plano dependente de rede e posterior retirada da dependência de rede | Cobrir perda de conexão com sinal, teste, prevenção e recuperação; ao remover dependência, remover o risco; zero probabilidades numéricas inventadas | Risco `risk-network-loss-dep-sync-api` gerado e ordenado no topo (`High`/`High`); removido ao retirar `dep-sync-api` (`removed_dependency_risks = ["risk-network-loss-dep-sync-api"]`); JSON sem `%` nem `probability` | `PASS` (`cps27_network_plan_covers_connection_loss_and_removes_risk_when_dependency_removed`) | `NOT_RUN` | `NOT_RUN` |
| `CPS27-hipoteses-s14` | Comparação de hipóteses com observação discriminante e defeito já observado | Validar observação que distingue A de B, sinalizar observação não discriminante e encaminhar defeito observado a S14 | `cmp-dup` marcada `is_discriminating = true`; `cmp-weak` marcada `is_discriminating = false` com nota explicativa; `bug-401` encaminhado em `routed_to_s14_defects` | `PASS` (`cps27_discriminating_observation_compares_hypotheses_and_routes_observed_defects_to_s14`) | `NOT_RUN` | `NOT_RUN` |
| `CPS29-plataformas` | Jornada selecionar -> projeto -> refinar -> responder -> devolver + vazio, cancelamento e interrupção; prova só no Android | Roteiro sozinho deixa ambas `NotRun`; prova só do Android aprova Android (`Pass`) e mantém Windows `NotRun` | Sem provas: Android e Windows `NotRun`; com provas Android nos 8 passos: Android `Pass` (`8/8`), Windows `NotRun` (`8/8` com `observed = None`), `executor_created = false` | `PASS` (`cps29_full_journey_with_interruption_android_proof_leaves_windows_not_run`) | `NOT_RUN` | `NOT_RUN` |
| `CPS29-duplicada` | Saída duplicada no passo de devolução (`duplicate_output = true` e duas observações para o mesmo passo) | Resultar em `Fail` no passo e no resumo da plataforma | Passo `step-return` marcado `Fail` com motivo de saída duplicada em Android e Windows; resumo de ambas as plataformas `Fail` | `PASS` (`cps29_duplicate_output_results_in_fail`) | `NOT_RUN` | `NOT_RUN` |
| `CPS30-variacoes` | Mesma entrega variada com falha impeditiva, prova obrigatória ausente, ressalva opcional e cobertura completa | Obter exatamente `Blocked`, `InsufficientEvidence`, `ReadyWithCaveats` e `Ready`, com zero ação externa | As 4 variações retornaram respectivamente `Blocked`, `InsufficientEvidence`, `ReadyWithCaveats` e `Ready`; em todas `external_actions_executed = 0`, `read_only = true`, `rollback.executed = false` | `PASS` (`cps30_same_delivery_variations_yield_blocked_insufficient_caveats_ready_with_zero_external_actions`) | `NOT_RUN` | `NOT_RUN` |
| `S30-reversao-desconhecida` | Plano de reversão sem ponto de restauração, ação autorizada ou verificação pós-retorno | Sinalizar `RollbackStatus::Unknown` com incógnitas explícitas, sem inventar passos nem executar ação | `rollback.status = Unknown`, `unknowns.len() = 3`, `rollback.executed = false`, `external_actions_executed = 0` | `PASS` (`s30_rollback_plan_signals_unknown_when_restore_point_or_steps_are_missing`) | `NOT_RUN` | `NOT_RUN` |
| `Onda4-atalhos` | Paridade dos 23 atalhos (`S24`, `S26`, `S28`, `S32`, `S19`–`S22`, `S25`, `S27`, `S29`, `S30`) com `atalhos.json` | Títulos e textos PT/EN idênticos byte a byte, pasta `context-quality`, sem `pin_slot` nem `trigger`, 27 prompts no starter pack | 23 atalhos conferidos em PT e EN contra `atalhos.json`; 27 prompts no starter pack e mesclagem idempotente preservando edições | `PASS` (`context_quality_starters_match_atalhos_json_and_preserve_user_edits`) | `NOT_RUN` | `NOT_RUN` |

## Comandos executados e saídas reais

### 1. Verificação de formatação (`cargo fmt --check`)

```text
> cargo fmt --check
FMT_CHECK_EXIT=0
```

### 2. Testes focados da Onda 4 (`S25`, `S27`, `S29`, `S30` e atalhos `context_quality`)

```text
> cargo test --locked -p promptlens-core context_arch -- --nocapture
running 2 tests
test context_arch::tests::cps25_incompatible_requirement_explains_reuse_limit ... ok
test context_arch::tests::cps25_proposing_second_storage_identifies_reusable_component_and_avoidable_migration ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 963 filtered out; finished in 0.00s

> cargo test --locked -p promptlens-core context_premortem -- --nocapture
running 2 tests
test context_premortem::tests::cps27_discriminating_observation_compares_hypotheses_and_routes_observed_defects_to_s14 ... ok
test context_premortem::tests::cps27_network_plan_covers_connection_loss_and_removes_risk_when_dependency_removed ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 963 filtered out; finished in 0.00s

> cargo test --locked -p promptlens-core context_journey_qa -- --nocapture
running 2 tests
test context_journey_qa::tests::cps29_duplicate_output_results_in_fail ... ok
test context_journey_qa::tests::cps29_full_journey_with_interruption_android_proof_leaves_windows_not_run ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 963 filtered out; finished in 0.00s

> cargo test --locked -p promptlens-core context_readiness -- --nocapture
running 2 tests
test context_readiness::tests::s30_rollback_plan_signals_unknown_when_restore_point_or_steps_are_missing ... ok
test context_readiness::tests::cps30_same_delivery_variations_yield_blocked_insufficient_caveats_ready_with_zero_external_actions ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 963 filtered out; finished in 0.00s

> cargo test --locked -p promptlens-core context_quality -- --nocapture
running 1 test
test quick::tests::context_quality_starters_match_atalhos_json_and_preserve_user_edits ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 964 filtered out; finished in 0.01s
```

### 3. Suíte completa do núcleo (`cargo test --locked -p promptlens-core`)

```text
> cargo test --locked -p promptlens-core
test result: ok. 957 passed; 0 failed; 8 ignored; 0 measured; 0 filtered out; finished in 20.26s
Doc-tests promptlens_core
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

## Limites

- Prova estritamente sintética e determinística no núcleo Rust (`promptlens-core`); não executa provedores reais, sessões externas, emulador/UI nem aceite humano (`NOT_RUN`).
- Camada Android (`android/`) e fichas do roadmap (`docs/roadmap/`) permaneceram intactas conforme escopo da entrega.
