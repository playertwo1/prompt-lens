# QA — Fase C5 (Rust / Windows)

- **Branch**: `feat/composicao-c0-c5`
- **Escopo**: C5.1 a C5.6 + CPC5 em `promptlens-core` (Windows).

## Arquivos alterados

- [advisor.rs](../../../../crates/promptlens-core/src/swarm/advisor.rs): estendido com `DeliveryDependency`, `BudgetTier`, `TargetSupportStatus`, `ExperimentalProfile`, `ExtendedAdvisorInput`, `ExtendedModeAdvice` e `recommend_mode_extended` — 100% retrocompatível com `recommend_mode` e as 81 combinações existentes.
- [pilots.rs](../../../../crates/promptlens-core/src/swarm/pilots.rs) (novo): modelos puros e determinísticos para:
  - **C5.2 (`InterfaceAgreementPilot`)**: líder + 2 pares + verificador identificado, contrato JSON congelado (`InterfaceContract`), `shared_task_list_available` respeitado, exemplo `csv_import_example` conforme `EVIDENCIAS.md#7` e `simulate_contract_incompatibility`.
  - **C5.3 (`VersionReconciliationPilot`)**: autor e verificador(es) separados, objeções com `criterion`, `evidence` e `pinned_version`, `preserves_r12_scope == true`, reabertura seletiva apenas das conclusões afetadas e `ReviewerVerdict::NotRun` nunca contado como aprovação.
  - **C5.4 (`ProfileComparisonRow`, `evaluate_promotion_decision`)**: comparação estruturada sobre o mesmo pedido/versão (cobertura, falhas críticas, conflitos, chamadas, contexto repetido, tentativas, `duration_ms: Option<u64>`, `cost_usd_observed: Option<f64>`) aplicando CPC5 estrito.
  - **C5.5 (`versioned_target_matrix`)**: matriz de destinos (`Antigravity`, `CodexSubagents`, `ClaudeSubagents`, `ClaudeAgentTeams`) baseada em fontes versionadas do repositório, sem editar configurações externas; pilotos externos permanecem `NOT_RUN`.
- [mod.rs](../../../../crates/promptlens-core/src/swarm/mod.rs): exporta `pub mod pilots; pub use pilots::*;`.

## Casos e resultados (C5.1 – C5.5)

| ID | Caso | Resultado esperado | Resultado observado | Status |
|---|---|---|---|---|
| C5.1 | `c5_1_manual_override_is_never_overwritten` | Escolha manual nunca é sobrescrita mesmo com destino indisponível ou orçamento baixo | `mode == Teamwork`, `manual_override_preserved == true`, avisos emitidos | PASS (local) |
| C5.1 | `c5_1_low_budget_and_unavailable_target_favor_single_agent` | Orçamento baixo ou destino indisponível recai para agente único | `mode == SingleAgent`, `reason == NoClearGain`, `fell_back_to_single_agent == true` | PASS (local) |
| C5.1 | `c5_1_shared_interface_suggests_pilot_and_peer_relay_when_needed` | Interface compartilhada sugere `InterfaceAgreementPilot` opt-in; sem suporte confirmado sinaliza mediação pelo coordenador | `experimental_profile == InterfaceAgreementPilot`, `requires_coordinator_relay == true` | PASS (local) |
| C5.1 | `c5_1_mutually_coupled_broad_task_avoids_parallel_swarm` | Tarefa ampla com entregas mutuamente acopladas evita enxame paralelo | `mode == SingleAgent`, `fell_back_to_single_agent == true` | PASS (local) |
| C5.2 | `c5_2_interface_agreement_pilot_validates_and_detects_breaking_contract_change` | Contrato congelado válido; alteração incompatível (campo removido/renomeado ou tipo alterado) é bloqueada antes da consolidação | `compatible == false`, `blocked_before_consolidation == true`, `invalid_lines` e `status` reportados | PASS (local) |
| C5.3 | `c5_3_reconciliation_pilot_reopens_only_affected_and_never_approves_not_run` | Reabre apenas `c1`, mantém `c2` intocada, marca revisor ausente como `NotRun` e nunca aprova | `reopened_conclusions == ["c1"]`, `untouched_conclusions == ["c2"]`, `not_run == 1`, `approved == false` | PASS (local) |
| C5.3 | `c5_3_rejects_same_author_and_verifier_and_r12_violation` | Autor igual a verificador e violação de escopo R12 são rejeitados | `AuthorMatchesVerifier` e `R12ScopeViolated` reportados | PASS (local) |
| C5.4 | `c5_4_comparison_and_cpc5_keep_simple_on_tie_or_not_run` | Sem execução observada no destino mantém piloto opt-in (`NOT_RUN`); empate favorece opção simples | `KeepAsOptInPilotNotRun` e `RejectKeepSimple` conforme esperado | PASS (local) |
| C5.5 | `c5_5_versioned_target_matrix_covers_four_targets_and_keeps_external_pilots_not_run` | Matriz cobre os 4 destinos com fontes versionadas e pilotos externos em `NOT_RUN` | 4 destinos presentes; `ClaudeAgentTeams` marcado `experimental` com `direct_peer_dialogue` e `shared_task_list`; todos externos `NOT_RUN` | PASS (local) |

## Matriz de destinos (C5.5 — fontes versionadas, sem edição de configuração externa)

| Destino | Suporte | Conversa direta | Lista compartilhada | Verificador entre modelos | Fonte versionada | Piloto externo |
|---|---|---|---|---|---|---|
| `Antigravity` | `supported` | não | não | sim | `templates.rs` + `EVIDENCIAS.md#7` | `NOT_RUN` (sem execução real no destino) |
| `CodexSubagents` | `supported` | não | não | não | `templates.rs` + `C5-COLABORACAO.md` | `NOT_RUN` (sem acesso/orçamento autorizado) |
| `ClaudeSubagents` | `supported` | não | não | não | `templates.rs` + `EVIDENCIAS.md#7` | `NOT_RUN` (sem execução real no destino) |
| `ClaudeAgentTeams` | `experimental` | sim | sim | não | `contracts.rs` + `EVIDENCIAS.md#7` | `NOT_RUN` (experimental; pendente de acesso/orçamento) |

## Decisão honesta CPC5 (C5.6 — Cliente Windows / Rust)

Regra aplicada: **sem execução real observada no destino, manter como perfil piloto opt-in / `NOT_RUN` para promoção a opção permanente. Empate ou ausência de prova real favorece a opção simples.**

| Perfil | Decisão CPC5 | Versão / Caso | Limites | Alternativa simples preservada |
|---|---|---|---|---|
| `InterfaceAgreementPilot` | **Manter como opt-in experimental (`NOT_RUN` para promoção)** | `csv-import-v1` / `1.0.0` | Apenas simulação local de contrato e compatibilidade JSON; sem execução real com 2 pares + líder + verificador no destino | `SingleAgent` (ou `Subagent` / delegação simples centralizada no coordenador) |
| `VersionReconciliationPilot` | **Manter como opt-in experimental (`NOT_RUN` para promoção)** | `v1 -> v2` (`c1`, `c2`) | Apenas validação local de separação autor/verificador, reabertura seletiva e preservação de R12; sem revisão real em múltiplos modelos no destino | `SingleAgent` (ou fluxo atual de revisão sem extensão do estilo genérico `Revisão` de R12) |

## Resultados dos comandos de validação

```text
cargo test -p promptlens-core --lib swarm:: -> ok. 146 passed; 0 failed; 0 ignored; finished in 3.34s
cargo check --workspace                     -> Finished `dev` profile [unoptimized + debuginfo] target(s) in 1m 11s
```

## Separação de provas

- **Prova local**: `PASS` — 146 testes de `swarm::` passaram (incluindo as 81 combinações legadas do conselheiro e os 9 testes novos de C5.1–C5.5) no Windows com `CARGO_TARGET_DIR=C:\Users\notefael\.cache\cargo-target`.
- **Execução no destino**: `NOT_RUN` — nenhum agente externo foi disparado em Antigravity, Codex, Claude Subagents ou Claude Agent Teams.
- **Aceite humano**: `NOT_RUN` — pendente de revisão humana dos perfis piloto e da documentação CPC5.
