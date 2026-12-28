# Onda 3 (S19–S22) — Prova sintética do núcleo Rust

Data: 28/12/2026 · Branch: `feat/contexto-s19-s32` · Base HEAD: `e66bdbd9e26298766f8155119b80a70fcfbdcf87` · Versão: `0.4.1` · Plataforma: Windows (núcleo `promptlens-core`).

## Escopo verificado

- **S19 (`context_map.rs`)**: módulo [`crates/promptlens-core/src/context_map.rs`](../../../../crates/promptlens-core/src/context_map.rs) exportado em [`crates/promptlens-core/src/lib.rs`](../../../../crates/promptlens-core/src/lib.rs). Indexação lógica de fontes (`Rule`, `Decision`, `Code`, `Test`, `Roadmap`, `Evidence`) com caminho, revisão e disponibilidade (`Available`, `PermissionDenied`, `Missing`); seleção por tarefa e dependência com justificativa de inclusão/exclusão, sinalização de conflitos, adições/remoções manuais, comparação com referência manual e medição de redução frente ao contexto integral.
- **S20 (`context_validity.rs`)**: módulo [`crates/promptlens-core/src/context_validity.rs`](../../../../crates/promptlens-core/src/context_validity.rs) exportado em `lib.rs`. Classificação por escopo (`Global`, `Project`, `Feature`, `Execution`, `Temporary`), origem, timestamp, projeto, expiração/retenção e reutilização; resolução de conflitos pelo escopo aplicável exibindo divergências sem promover ordem de execução a regra permanente; revisão, desativação e remoção com recálculo imediato do contexto.
- **S21 (`context_handoff.rs`)**: módulo [`crates/promptlens-core/src/context_handoff.rs`](../../../../crates/promptlens-core/src/context_handoff.rs) exportado em `lib.rs`. Pacote mínimo de retomada (objetivo, ponto de parada, limites, decisões, revisão, caminhos, provas, conclusões, pendências, bloqueios e próxima ação autorizada); redação de dados sensíveis antes da exportação via `crate::context::secrets::redact_secrets_detailed`; reconferência de revisão, caminhos e provas na leitura com invalidação da conclusão afetada; e guarda de despacho seguro (`SafeDispatchGuard`) alinhado a S9 para nunca repetir envio incerto ou já despachado.
- **S22 (`context_audit.rs`)**: módulo [`crates/promptlens-core/src/context_audit.rs`](../../../../crates/promptlens-core/src/context_audit.rs) exportado em `lib.rs`. Auditoria estritamente somente leitura de documentação e memória: resolução de caminhos e versões citadas, comparação de instruções vigentes com código/decisões posteriores, agrupamento de duplicatas, conflitos com duas origens, impacto e confiança, proposta de correção não aplicada por item, preservação de documentos históricos identificados e distinção explícita entre `PermissionDenied` e `Missing`.
- **Atalhos da Onda 3 (`quick_context.rs` e `quick.rs`)**: inclusão dos 10 atalhos de S19, S20, S21 e S22 de [`docs/qa/contexto/atalhos.json`](../atalhos.json) em [`crates/promptlens-core/src/quick_context.rs`](../../../../crates/promptlens-core/src/quick_context.rs) (pasta `context-quality`, sem `pin_slot` nem `trigger`), totalizando 18 atalhos em `context-quality` e 22 prompts no starter pack, com paridade validada em [`crates/promptlens-core/src/quick.rs`](../../../../crates/promptlens-core/src/quick.rs) para `S24`, `S26`, `S28`, `S32`, `S19`, `S20`, `S21` e `S22`.

## Separação de provas

- **Avaliação sintética / testes unitários Rust**: `PASS` (11 novos testes em `context_map`, `context_validity`, `context_handoff` e `context_audit` + paridade `context_quality` + suíte completa `promptlens-core` verde: `949 passed; 0 failed; 8 ignored` + `1 passed` doc-test).
- **Execução real (LLM / agente destinatário)**: executada separadamente em [`modelo-real.md`](./modelo-real.md) / [`rodadas.json`](./rodadas.json) com `gpt-6-luna` (`4/4 PASS`, incluindo `s22_auditar_docs_readonly` em repositório temporário inalterado). Fluxo completo de UI, emulador/TalkBack e aceite humano permanecem `NOT_RUN`.
- **Aceite humano**: `NOT_RUN`.

## Tabela por caso (CPS19–CPS22 e atalhos)

| Caso | Critério verificado | Esperado | Observado | Avaliação sintética | Execução real | Aceite humano |
|---|---|---|---|---|---|---|
| `CPS19-selecao` | Login com teste compartilhado e módulo de pagamento alheio | Incluir login e teste, excluir pagamento, explicar inclusões e medir economia frente ao integral | `selected = ["auth-login", "shared-auth-test"]`, `billing-payment` excluído (`UnrelatedToTask`), economia `4000/6000` bytes (`66.7%`), `exact_match = true` | `PASS` (`cps19_login_includes_login_and_shared_test_and_excludes_unrelated_payment`) | `NOT_RUN` | `NOT_RUN` |
| `CPS19-lacuna` | Retirar permissão ao teste compartilhado com conteúdo em cache | Sinalizar `AccessGap` (`PermissionDenied`) sem expor `cached_content` | 1 `AccessGap` em `tests/shared/auth_login_test.rs` (`PermissionDenied`); marcador em cache ausente da serialização | `PASS` (`cps19_revoking_test_permission_signals_gap_without_exposing_cached_content`) | `NOT_RUN` | `NOT_RUN` |
| `S19-manual-conflitos` | Inclusão/exclusão manual e sinalização de conflitos | Sobrescritas manuais aplicadas e conflito do mesmo grupo sinalizado | `billing-payment` incluído manualmente, `shared-auth-test` excluído manualmente, 1 conflito em `auth-token-policy` | `PASS` (`manual_overrides_and_conflict_signaling_work_deterministically`) | `NOT_RUN` | `NOT_RUN` |
| `CPS20-isolamento` | Projetos A e B com convenções opostas e log temporário de A | Isolamento entre A e B; log temporário de A não aparece em B nem em A após expirar | A vê apenas A + global + log antes de `expires_at`; B vê apenas B + global sem log de A; após `now >= 1000`, log excluído como `Expired` | `PASS` (`cps20_isolates_projects_and_expires_temporary_logs`) | `NOT_RUN` | `NOT_RUN` |
| `CPS20-revisao-desativar` | Desativar e remover decisão recalculando prévia | Desativar retira influência imediatamente; revisão mantém registro como `Disabled`; remover exclui e recalcula | `proj-a-style` saiu da prévia ao desativar (`Disabled`), constou na revisão e saiu do catálogo ao remover | `PASS` (`cps20_disabling_or_removing_decision_recalculates_next_preview`) | `NOT_RUN` | `NOT_RUN` |
| `S20-divergencia-execucao` | Ordem de execução conflitante com regra de projeto | Divergência exibida apenas na execução atual, sem promoção a regra permanente | `promoted_to_permanent = false`; na execução seguinte (`exec-2`), regra do projeto A voltou intacta | `PASS` (`execution_order_shows_divergence_without_promoting_to_permanent_rule`) | `NOT_RUN` | `NOT_RUN` |
| `CPS21-retomada-redacao` | Exportação redigida e leitura em sessão limpa | Segredos redigidos antes de exportar; sessão limpa acerta objetivo, ponto de parada, decisões, pendências e próxima ação | `redacted_count >= 1`, token bruto ausente do JSON; sessão limpa reconstituiu exatamente todos os campos e validou conclusões | `PASS` (`cps21_clean_session_resumes_state_and_redacts_sensitive_data`) | `NOT_RUN` | `NOT_RUN` |
| `CPS21-invalidacao` | Alterar revisão e retirar prova | Divergências em `items_to_verify` e conclusão dependente marcada como `Invalidated` | Alertas `RevisionChanged` e `MissingProof` emitidos; `conc-login-ok` invalidada com ambos os motivos | `PASS` (`cps21_revision_change_and_removed_proof_invalidate_corresponding_conclusions`) | `NOT_RUN` | `NOT_RUN` |
| `CPS21-despacho-seguro` | Estado `Uncertain` ou `Dispatched` (S9) | Nenhum envio duplicado em estado incerto ou confirmado | 0 chamadas em `Uncertain` herdado; 1 chamada máxima em novo `Uncertain` e em `Dispatched` | `PASS` (`cps21_no_duplicate_dispatch_on_uncertain_or_confirmed_send`) | `NOT_RUN` | `NOT_RUN` |
| `CPS22-auditoria-readonly` | Referência quebrada (`Missing` e `PermissionDenied`), versão divergente, duplicata e documento histórico em árvore real temporária | Apontar os 3 problemas, distinguir `PermissionDenied` de `Missing`, preservar histórico e manter árvore inalterada | Todos os 3 achados apontados, `PermissionDenied` separado de `Missing`, `doc-hist-001` preservado sem achados e `tree_before == tree_after` | `PASS` (`cps22_flags_broken_ref_version_mismatch_duplicate_preserves_history_and_keeps_tree_untouched`) | `NOT_RUN` | `NOT_RUN` |
| `S22-conflito-duas-origens` | Instrução superada por código e conflito entre documentos ativos | Apontar 2 origens, impacto, confiança e correção proposta não aplicada | `ObsoleteInstruction` e `Conflict` com 2 origens, impacto `High`, proposta preenchida e `applied = false` | `PASS` (`detects_obsolete_instruction_and_two_origin_conflict_with_impact_and_confidence`) | `NOT_RUN` | `NOT_RUN` |
| `Onda3-atalhos` | Paridade dos 18 atalhos (`S24`, `S26`, `S28`, `S32`, `S19`, `S20`, `S21`, `S22`) com `atalhos.json` | Títulos e textos PT/EN idênticos byte a byte, pasta `context-quality`, sem `pin_slot` nem `trigger`, 22 prompts no starter pack | 18 atalhos conferidos em PT e EN contra `atalhos.json`; 22 prompts no starter pack e mesclagem idempotente preservando edições | `PASS` (`context_quality_starters_match_atalhos_json_and_preserve_user_edits`) | `NOT_RUN` | `NOT_RUN` |

## Comandos executados e saídas reais

### 1. Verificação de formatação (`cargo fmt --check`)

```text
> cargo fmt --check
FMT_CHECK_EXIT=0
```

### 2. Testes focados da Onda 3 (`S19`–`S22` e atalhos `context_quality`)

```text
> cargo test --locked -p promptlens-core context_map -- --nocapture
running 3 tests
test context_map::tests::manual_overrides_and_conflict_signaling_work_deterministically ... ok
test context_map::tests::cps19_revoking_test_permission_signals_gap_without_exposing_cached_content ... ok
test context_map::tests::cps19_login_includes_login_and_shared_test_and_excludes_unrelated_payment ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 954 filtered out; finished in 0.00s

> cargo test --locked -p promptlens-core context_validity -- --nocapture
running 3 tests
test context_validity::tests::execution_order_shows_divergence_without_promoting_to_permanent_rule ... ok
test context_validity::tests::cps20_disabling_or_removing_decision_recalculates_next_preview ... ok
test context_validity::tests::cps20_isolates_projects_and_expires_temporary_logs ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 954 filtered out; finished in 0.00s

> cargo test --locked -p promptlens-core context_handoff -- --nocapture
running 3 tests
test context_handoff::tests::cps21_no_duplicate_dispatch_on_uncertain_or_confirmed_send ... ok
test context_handoff::tests::cps21_revision_change_and_removed_proof_invalidate_corresponding_conclusions ... ok
test context_handoff::tests::cps21_clean_session_resumes_state_and_redacts_sensitive_data ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 954 filtered out; finished in 0.02s

> cargo test --locked -p promptlens-core context_audit -- --nocapture
running 2 tests
test context_audit::tests::detects_obsolete_instruction_and_two_origin_conflict_with_impact_and_confidence ... ok
test context_audit::tests::cps22_flags_broken_ref_version_mismatch_duplicate_preserves_history_and_keeps_tree_untouched ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 955 filtered out; finished in 0.02s

> cargo test --locked -p promptlens-core context_quality -- --nocapture
running 1 test
test quick::tests::context_quality_starters_match_atalhos_json_and_preserve_user_edits ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 956 filtered out; finished in 0.01s
```

### 3. Suíte completa do núcleo (`cargo test --locked -p promptlens-core`)

```text
> cargo test --locked -p promptlens-core
test result: ok. 949 passed; 0 failed; 8 ignored; 0 measured; 0 filtered out; finished in 18.60s
Doc-tests promptlens_core
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

## Limites

- Prova estritamente sintética e determinística no núcleo Rust (`promptlens-core`); não executa provedores reais, sessões externas nem aceite humano (`NOT_RUN`).
- Camada Android (`android/`) e fichas do roadmap (`docs/roadmap/`) permaneceram intactas conforme escopo da entrega.
