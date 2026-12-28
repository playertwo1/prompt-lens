# Evidência Windows (Rust) — Onda 1 (`w1-pacote` e `w1-s26`)

- **Branch**: `feat/contexto-s19-s32`
- **Data**: 2026-12-28
- **Ambiente**: Windows · comandos Cargo via `pesado.py` com `--locked`
- **Tipo de prova**: testes unitários/contrato automatizados (sintéticos) e geração da fixture `quick.json`. O uso na janela real está em "Janela real". Aceite humano: `NOT_RUN`.

## Comandos executados e contagens reais

Todos os comandos abaixo rodaram após a última edição do código Rust (incluindo a atualização dos 5 textos da S24 em `docs/qa/contexto/atalhos.json`):

1. **Exportação das fixtures** (`docs/qa/android/fixtures/quick.json`):
   ```powershell
   python "<scratch>\pesado.py" <repo> cargo run --locked -p promptlens-core --example exportar_fixtures
   ```
   - **Resultado**: `PASS` (saída `0` em `33s`; gravou `prompts.json`, `niveis.json`, `segredos.json`, `variaveis.json`, `quick.json`, `regras.json`).

2. **Quick Prompts e pacote inicial (`promptlens-core`)**:
   ```powershell
   python "<scratch>\pesado.py" <repo> cargo test --locked -p promptlens-core quick
   ```
   - **Resultado**: `PASS` (saída `0` em `40s`; `53 passed; 0 failed; 0 ignored; 0 measured; 886 filtered out; finished in 1.16s`).
   - **Cobertura relevante**: `starter_pack` devolve 2 pastas (`starter-pack` com 4 itens nos slots 1–4 e `context-quality` com 7 itens das fatias S24, S26 e S28 sem `pin_slot` nem `trigger`); `context_quality_starters_match_atalhos_json_and_preserve_user_edits` confere id, título e texto PT/EN caractere por caractere contra `docs/qa/contexto/atalhos.json`, preservação de item editado/slot e idempotência em dois `merge_starter_pack`.

3. **Contrato S26 (`promptlens-core`)**:
   ```powershell
   python "<scratch>\pesado.py" <repo> cargo test --locked -p promptlens-core scope
   ```
   - **Resultado**: `PASS` (saída `0` em `3s`; `18 passed; 0 failed; 0 ignored; 0 measured; 921 filtered out; finished in 0.27s`).

4. **Quick Prompts (`promptlens-app`)**:
   ```powershell
   python "<scratch>\pesado.py" <repo> cargo test --locked -p promptlens-app quick
   ```
   - **Resultado**: `PASS` (saída `0` em `94s`; `32 passed; 0 failed; 0 ignored; 0 measured; 419 filtered out; finished in 1.22s`).

5. **Estado S26 e i18n (`promptlens-app`)**:
   ```powershell
   python "<scratch>\pesado.py" <repo> cargo test --locked -p promptlens-app scope
   ```
   - **Resultado**: `PASS` (saída `0` em `33s`; `16 passed; 0 failed; 0 ignored; 0 measured; 435 filtered out; finished in 0.03s`).

6. **Formatação e lint**:
   ```powershell
   python "<scratch>\pesado.py" <repo> cargo fmt --check
   python "<scratch>\pesado.py" <repo> cargo clippy --locked -p promptlens-core -p promptlens-app --all-targets -- -D warnings
   ```
   - **Resultado**: ambos `PASS` (`cargo fmt --check` saída `0` em `10s`; `cargo clippy` saída `0` em `44s`).

## Casos de CPS26 no Windows

| Caso | Prova automatizada (sintética) | Janela real |
|---|---|---|
| Quatro modos preservam o limite | `PASS` — `scope::tests::matches_escopo_json_fixture_cases` (`crates/promptlens-core/src/scope.rs`) valida `requirements`, `exclusions`, `suggestions` e `expected` dos 4 modos contra `docs/qa/contexto/fixtures/escopo.json`. | `PASS`, ver "Janela real" |
| Nenhum modo impõe redesenho | `PASS` — `scope::tests::matches_escopo_json_fixture_cases` e `scope::tests::reapplying_replaces_previous_block_and_strip_restores_exact_original` preservam o pedido original byte a byte e só acrescentam o bloco do modo mantendo `"Limites do pedido, valem em qualquer escopo"` (e `"Limits in the request, valid in any scope"` em EN). | `PASS`, ver "Janela real" |
| Cancelar devolve o original exato | `PASS` — `state::scope::tests::scope_preview_cancel_preserves_exact_original_and_zero_model_calls` (`crates/promptlens-app/src/state/scope.rs`); botão `"Original"` também restaurado via `restore_scope_original_state` / `strip_scope`. | `PASS`, ver "Janela real" |
| `"continue"` fica igual nos 4 modos | `PASS` — `scope::tests::matches_escopo_json_fixture_cases` (`cps26-continue`, `continuacao-ok`) e `state::scope::tests::scope_preview_leaves_short_continuation_unchanged_in_all_modes`. | `PASS`, ver "Janela real" |
| Aplicar e desfazer | `PASS` — `state::scope::tests::scope_preview_apply_undo_reapply_and_restore_original_without_model_calls` aplica via `apply_scope_preview_state` empilhando `UndoEntry`, desfaz via `undo_state` devolvendo o original exato e valida reaplicação sem empilhar blocos. | `PASS`, ver "Janela real" |
| Zero chamadas de modelo | `PASS` — funções puras em `scope.rs` e `state::scope::tests` confirmam `enhance_gen == 0`, `phase == Phase::Idle` e `result.is_none()`. | `PASS`, ver "Janela real" |
| Casos extras do contrato (`EN`, `CRLF`, `"sem"` em palavra, `/slash`) | `PASS` — `scope::tests::handles_english_crlf_word_boundaries_and_slash_commands` e `i18n::scope_action_keys_localize_in_both_languages`. | `NOT_RUN` |

## Janela real (28/12/2026)

Build de desenvolvimento, `APPDATA` apontando para um perfil descartável, controle por acessibilidade. O PromptLens instalado não foi tocado.

| Percurso | Observado |
|---|---|
| Abrir Escopo com "Troque a cor do botão sem alterar o layout. Se der, atualize a documentação" | Requisito, limite e sugestão separados; diferença contra o original visível |
| Aplicar cada um dos quatro modos e desfazer | Texto = original + bloco do modo com o limite; desfazer devolve o original |
| Cancelar e "Original" | Original exato |
| "continue" nos quatro modos | Sem mudança |
| Biblioteca | Pasta "Contexto e qualidade" com 7 atalhos; slots 1 a 4 iguais |

Depois da correção da divisão de escopo: `cargo test --locked -p promptlens-core -- scope quick` com 67 aprovados e 0 falhas; `cargo clippy -p promptlens-core -p promptlens-app --all-targets -- -D warnings` sem avisos.

## Pendências (`NOT_RUN`)

- `Esc` e `Tab` com teclado físico (a ferramenta precisaria tomar o foco da tela), Narrador e aceite humano.
- Fonte a 200%: fora do escopo por decisão do dono.
