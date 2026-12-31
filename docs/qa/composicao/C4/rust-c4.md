# QA — Fase C4 (Rust / Windows)

- **Branch**: `feat/composicao-c0-c5`
- **Base commit**: `d6904ff9` (`feat(skills): ativacao contextual, shortlist, conflitos e CPC3 (C3)`)
- **Escopo**: C4.1 a C4.6 + CPC4 em `promptlens-core` (Windows).

## Arquivos alterados

- [contracts.rs](../../../../crates/promptlens-core/src/swarm/contracts.rs) (novo): `SkillUseMode`, `StepSkillBinding`, `RoleStepContract`, `CatalogSkillSnapshot`, `TargetDelegationSupport`, `InvocationStatus`, `ContractValidationIssue`, `ContractValidationOptions`, `ContractValidationReport`, `validate_role_contracts`, `describe_target_rendering`, `render_role_contracts_markdown`, `format_contracts_for_enhance` e `pilot_esclarecer_planejar_revisar_contracts`.
- [mod.rs](../../../../crates/promptlens-core/src/swarm/mod.rs): exporta `contracts::*` e `try_build_swarm_system_directive_with_contracts`.
- [templates.rs](../../../../crates/promptlens-core/src/swarm/templates.rs): preserva `WorkerSlice` intacto (compatibilidade com rascunhos legados e `storage/mod.rs`), adiciona `role_contracts` opcional (`#[serde(default, skip_serializing_if = "Vec::is_empty")]`) em `SwarmPromptDraft` e renderiza a seção apenas quando preenchida (fixtures existentes preservadas byte a byte).
- [routine.rs](../../../../crates/promptlens-core/src/swarm/routine.rs): documenta explicitamente em `is_known_skill` que nomes internos (`esclarecer`, `planejar`, `revisar`) **não** equivalem automaticamente a IDs do catálogo.
- [enhance.rs](../../../../crates/promptlens-core/src/swarm/enhance.rs): adiciona `try_build_swarm_system_directive_with_contracts` (C4.4) mantendo `try_build_swarm_system_directive` inalterado para chamadas sem contratos, e inclui contratos compactos em `swarm_context_blocks` quando presentes.
- [context_routine.rs](../../../../crates/promptlens-core/src/context_routine.rs): estende `EditableRoutineStep` com `#[serde(default)]` e campos opcionais (`skill_binding`, `acceptance_evidence`, `stop_condition`, `write_paths`), mantendo `project_variant_allowed = false` (restrição S23 até piloto S18), e adiciona a ponte `to_role_step_contracts`.

## Casos e resultados (C4.1 – C4.6 / CPC4)

| ID | Caso | Resultado esperado | Resultado observado | Status |
|---|---|---|---|---|
| C4.1 | `c4_1_internal_names_do_not_auto_bind_to_skill_catalog` | Nomes internos (`esclarecer`, `planejar`, `revisar`) não criam `SkillRef` automático | `skill_binding == None` em todas as etapas do piloto e em `RoleStepContract::from_worker_slice` | PASS (local) |
| C4.2 | `c4_2_confirmed_invocation_requires_target_evidence` | Status `Confirmed` exige `target` e `evidence_ref` não vazios | Rejeitado com `InvocationMissingEvidence` quando vazio; aceito com referência de log | PASS (local) |
| C4.2 | `c4_2_detects_dependency_cycle` | Ciclo de dependência entre etapas é bloqueado | `DependencyCycle` detectado | PASS (local) |
| C4.3 | `c4_3_valid_flow_preserves_fields_method_owner_and_no_assumption_rule` | Fluxo válido preserva responsável, método, `SkillRef`, digest e regra de não presumir sucesso nem fiscalizar destino externo | Relatório válido, `local_preview_only == true`, `agents_dispatched == 0` e todas as cláusulas presentes no Markdown | PASS (local) |
| C4.3 (mutação 1) | `c4_3_mutation_missing_scope_input_is_blocked` | Remover saída `escopo` bloqueia `planejar` | `MissingRequiredInput { step_id: "planejar", field: "escopo" }` | PASS (local) |
| C4.3 (mutação 2) | `c4_3_mutation_invert_review_and_plan_detects_order_inversion_and_missing_input` | Inverter `revisar` e `planejar` detecta inversão e entrada produzida depois | `OrderInversion` + `MissingRequiredInput { produced_later_by: Some("planejar") }` | PASS (local) |
| C4.3 (mutação 3) | `c4_3_mutation_skill_version_and_digest_mismatch_are_detected` | Versão ou digest divergente frente ao catálogo é reportado | `SkillVersionMismatch` (2 vs 3) e `SkillDigestMismatch` detectados | PASS (local) |
| C4.3 (mutação 4) | `c4_3_mutation_parallel_write_conflict_is_detected` | Dois papéis paralelos com sobreposição em `write_paths` geram conflito | `ParallelWriteConflict` entre `worker-a` e `worker-b` | PASS (local) |
| C4.3 (mutação 5) | `c4_3_mutation_unavailable_delegation_respects_single_agent_fallback_flag` | Destino sem delegação explica impedimento e só oferece fallback individual quando permitido | `single_agent_fallback_offered == false` quando proibido e `true` quando permitido | PASS (local) |
| C4.4 | `c4_4_enhance_directive_integrates_contracts_without_bloating_simple_tasks` | Diretiva do Melhorar integra contratos concisos sem impor contratos longos para tarefas simples | Sem contratos quando vazio; quando preenchido mantém 1 comando inicial, 1 prompt, nenhuma verificação repetida e nota anti-inchaço | PASS (local) |
| C4.5 | `c4_5_target_rendering_covers_all_targets_and_unknown_support` | Cobertura de `Antigravity`, `CodexSubagents`, `ClaudeSubagents` e `ClaudeAgentTeams`, modo local vs dinâmico, custo estimado e suporte desconhecido | Todos os 4 destinos retornam `enforces_external_target == false`, modo local e custo estimado; `Unknown` reportado corretamente | PASS (local) |
| C4.6 | `c4_6_legacy_json_reopens_and_new_fields_preserve_s23_constraint` | JSON legado reabre sem erro; novos campos sobrevivem a salvar/reabrir; cancelar não salva; `project_variant_allowed == false`; `agents_dispatched == 0` | Passou em todas as asserções e ponte `to_role_step_contracts` não inventou `SkillRef` | PASS (local) |

## Resultados dos comandos de validação

```text
cargo test -p promptlens-core --lib swarm::       -> ok. 137 passed; 0 failed; 0 ignored
cargo test -p promptlens-core --lib context_routine -> ok. 3 passed; 0 failed; 0 ignored
cargo test -p promptlens-core --lib prompts::     -> ok. 44 passed; 0 failed; 0 ignored
cargo check --workspace                           -> Finished `dev` profile cleanly
```

## Separação de provas

- **Prova local**: `PASS` — todos os testes unitários acima e `cargo check --workspace` passaram no Windows com `CARGO_TARGET_DIR=C:\Users\notefael\.cache\cargo-target`.
- **Execução no destino**: `NOT_RUN` — não foram disparados agentes reais em Antigravity, Codex, Claude Subagents ou Claude Agent Teams (fora do escopo do criador textual).
- **Aceite humano**: `NOT_RUN` — pendente de revisão humana do fluxo e das mensagens finais.
