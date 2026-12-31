# C3 — Ativação contextual e conflitos (Rust / Windows)

**Worker**: `c3-rust`  
**Branch**: `feat/composicao-c0-c5`  
**Escopo**: C3.1 a C3.6 + CPC3 em `crates/promptlens-core/src/skills/` e `crates/promptlens-app/src/views/skills.rs`.

## 1. Resumo das alterações

| Item | Arquivo(s) | O que foi feito |
|---|---|---|
| **C3.1** | `crates/promptlens-core/src/skills/catalog.rs` | Adicionados campos estruturados separados do resumo visível em `Skill` e `StoredSkill` (com `#[serde(default)]`): `when_to_use`, `when_not_to_use`, `inputs`, `outputs`, `conflicts_with`, `availability`, `references`. Preservados `SkillRef` (`id`, `version`, `digest`), `origin`, `license`, `source`, `language` e `blocks`. `instructions` das 8 skills embutidas mantidas intactas para preservar digests fixos multiplataforma. |
| **C3.2** | `crates/promptlens-core/src/skills/catalog.rs`, `enhance.rs` | Adicionados `SkillAvailability` (`user_invocable`, `model_selectable`, `agent_preload`, `scopes`, `targets`, `path_patterns`), `SkillInvocationKind`, `SkillContextFilter`, `ContextExclusionReason` e `Skill::matches_context` reaproveitando `globset` (mesmo padrão de `context::instructions`). Constantes explícitas `TOOL_METADATA_DISCLAIMER_PT` / `_EN` reforçando que metadados nunca concedem permissões. |
| **C3.3** | `crates/promptlens-core/src/skills/enhance.rs` | Implementada shortlist local determinística `select_shortlist_for_auto` (`ShortlistResult`, `ShortlistEntry`, `ShortlistExclusion`) com filtro contextual prévio, pontuação por gatilhos positivos/negativos, explicação de inclusões/exclusões/"nenhuma skill" e registro de itens omitidos por orçamento/limite. Benchmark congelado de 28 casos implementado em `c3_3_frozen_comparison_summary_baseline_vs_local_shortlist`. |
| **C3.4** | `crates/promptlens-core/src/skills/catalog.rs`, `enhance.rs` | As 8 skills embutidas foram enriquecidas com `when_to_use`, `when_not_to_use`, `inputs`, `outputs` e `conflicts_with` conforme `EVIDENCIAS.md#6`. Em `Combined`: `detect_combined_conflicts` sinaliza incompatibilidades mútuas (ex.: `revisar-qualidade` vs `revisar-prompt`) e o prompt de sistema exige um responsável principal por entrega, fusão de checagens repetidas, explicação de conflitos e prevalência de restrição explícita do usuário. |
| **C3.5** | `crates/promptlens-core/src/skills/catalog.rs`, `enhance.rs`, `views/skills.rs` | Adicionados `SkillReference`, `ReferenceSelection`, `validate_local_reference_path` (rejeita URLs externas, caminhos absolutos e `..`) e `select_references_within_budget`. `SkillEnhanceRequest` aceita `reference_ids` e `reference_budget_chars` (`#[serde(default)]`) e registra explicitamente em `warnings` os IDs omitidos por orçamento. Nenhum link externo é buscado e nenhum script é executado. |
| **C3.6** | `crates/promptlens-core/src/skills/catalog.rs` | Implementados `audit_catalog` (`CatalogAuditKind`, `CatalogAuditFinding`) e `check_target_compatibility` (`TargetCompatibility`: `Confirmed` / `Unavailable` / `Unknown`). Confronto documentado com `ATALHOS.md` abaixo; nenhuma nova skill embutida criada. |

## 2. Resultado do benchmark congelado C3.3

Comando executado:
```powershell
cargo test -p promptlens-core --lib skills:: -- --nocapture
```

Saída exata:
```text
C3.3 BENCHMARK (cases=28, none_cases=5) | baseline: fp=3 om=12 none_ok=5/5 avg_chars=849 | shortlist: fp=1 om=0 none_ok=5/5 avg_chars=269
```

| Métrica | Baseline (resumo) | Shortlist local (`select_shortlist_for_auto`) | Delta |
|---|---:|---:|---:|
| Casos avaliados | 28 | 28 | — |
| Falsos positivos (`fp`) | 3 | 1 | -2 (-66,7%) |
| Omissões (`om`) | 12 | 0 | -12 (-100%) |
| Nenhuma seleção correta (`none_ok`) | 5/5 | 5/5 | 0 |
| Tamanho médio do contexto (`avg_chars`) | 849 chars | 269 chars | -580 chars (-68,3%) |

**Decisão CPC3 sobre o ranking**: A shortlist local reduziu falsos positivos (3 → 1), eliminou omissões (12 → 0), manteve 5/5 acertos em "nenhuma skill" e reduziu o contexto médio em 68,3% (849 → 269 chars) no conjunto congelado. A função `select_shortlist_for_auto` está pronta e validada; o fluxo `Auto` padrão em `build_skill_enhance_prompt_with_context` permanece preservando o resumo completo do catálogo para não alterar o contrato de seleção do modelo antes de uma rodada com modelo real e aceite humano, enquanto a shortlist fica exposta com diagnósticos completos.

## 3. Confronto das 3 capacidades candidatas (C3.6 vs `ATALHOS.md`)

| Candidata (`EVIDENCIAS.md#6`) | Confronto com `docs/qa/contexto/ATALHOS.md` | Decisão |
|---|---|---|
| `auditar-catalogo` | `ctx-auditar-docs` (S22) audita documentação do projeto, não o catálogo de skills. Não há atalho equivalente. | **Diagnóstico local** (`audit_catalog` em `catalog.rs`). Detecta ausentes, duplicadas, gatilhos ambíguos, conflitos, incompatibilidade de destino e referências não executadas. **Não criar nova skill embutida.** |
| `revisar-compatibilidade` | Sem equivalente em `ATALHOS.md`. | **Diagnóstico local** (`check_target_compatibility` em `catalog.rs`). Retorna `Confirmed`, `Unavailable` ou `Unknown` sem conceder ferramentas. **Não criar nova skill embutida.** |
| `revisar-passagem-etapas` | Sobrepõe `ctx-rotina` (S23, extensão de `planejar`), que já trata divisão de entregas e passagem entre produtor e consumidor. | **Estender prévia / S23**, sem criar nova skill embutida. |

## 4. Matriz CPC3 e estados de prova

| Critério CPC3 | Evidência / Teste | Prova local | Execução no destino | Aceite humano |
|---|---|---|---|---|
| Catálogo legado continua utilizável | `skills::catalog::tests::c3_1_legacy_catalog_json_without_new_fields_decodes_and_preserves_ref` | PASS | NOT_RUN (sem execução em cliente externo nesta tarefa) | NOT_RUN (aguarda revisão humana) |
| Digests fixos multiplataforma preservados | `built_in_v2_digests_match_fixed_cross_platform_values`, `s11_s13_s14_built_in_digests_match_fixed_cross_platform_values` | PASS | NOT_RUN | NOT_RUN |
| Filtro contextual (escopo, destino, forma de uso, caminho) | `skills::catalog::tests::c3_2_context_filter_applies_invocation_scope_target_and_paths` | PASS | NOT_RUN | NOT_RUN |
| Benchmark congelado C3.3 (28 casos) | `skills::enhance::tests::c3_3_frozen_comparison_summary_baseline_vs_local_shortlist` | PASS | NOT_RUN | NOT_RUN |
| 8 skills enriquecidas + conflitos em `Combined` | `c3_4_built_in_skills_have_structured_metadata_and_conflicts`, `c3_4_combined_warns_on_conflicting_skills_and_preserves_user_constraints` | PASS | NOT_RUN | NOT_RUN |
| Referências sob demanda dentro do orçamento e bloqueio de links/caminhos externos | `c3_5_local_references_reject_external_or_parent_paths_and_respect_budget`, `c3_5_on_demand_references_are_included_within_budget_and_omissions_reported` | PASS | NOT_RUN | NOT_RUN |
| Auditoria local do catálogo e compatibilidade com destino | `skills::catalog::tests::c3_6_audit_catalog_detects_missing_duplicates_conflicts_and_targets` | PASS | NOT_RUN | NOT_RUN |

## 5. Validação executada

- `cargo test -p promptlens-core --lib skills:: -- --nocapture`: **PASS** (`102 passed; 0 failed; 0 ignored; 0 measured; 956 filtered out; finished in 0.28s`).
- `cargo check --workspace`: **PASS** (`Finished dev profile [unoptimized + debuginfo] target(s) in 1m 11s`).
