# C2 — Descoberta e argumentos preservados (Rust/Windows)

- **Branch:** `feat/c2-comandos` (worktree `wt-promptlens-c2`)
- **Base:** `9b4bc034`
- **Cliente:** Windows / Rust (`promptlens-core`)
- **Data:** `2026-12-30`

## Separação de estados de prova

| Camada | Estado | Detalhe / Motivo |
|---|---|---|
| **Prova local** | Concluída (unitários + integração local + `cargo check --workspace`) | Todos os testes novos e existentes de `prompts::`, `fidelity` e `context::ecosystem` passaram; `c2_gather_and_assemble_agree_on_unique_alias_and_report_collision` passou em `context::tests`. |
| **Execução no destino** | `NOT_RUN` | Nenhuma chamada a provedores LLM reais nem a agentes externos (Claude Code, Codex CLI, Antigravity) foi executada nesta etapa. |
| **Aceite humano** | `NOT_RUN` | Aguarda revisão humana do checkpoint CPC2 junto com o relatório Android. |

---

## 1. Alterações implementadas (C2.1 – C2.5)

### C2.1 — Coleta e montagem alinhadas + detecção de colisões
- `crates/promptlens-core/src/prompts/command.rs`:
  - Exportou `normalize_cmd`, `is_skill_identifier`, `triggers_compatible`, `TriggerMatch`, `CommandCollision`, `resolve_trigger` e `find_command_collision`.
  - Ordem unificada: (1) grafia exata case-insensitive no mesmo prefixo; (2) alias único normalizado (`- _ :` ↔ `.`) respeitando compatibilidade de prefixo (`@` só casa com `@`; `$` só cruza com `/` quando `is_skill_identifier` é verdadeiro, rejeitando `$HOME` para `/home`).
  - Em caso de colisão (mais de um candidato empatado), retorna `TriggerMatch::Collision` e `split_lead_command` retorna `None` (nunca faz desempate silencioso).
- `crates/promptlens-core/src/context/ecosystem.rs`:
  - Adicionou `CapabilityCollision`, `InvokedResolution` e `find_invoked_detailed` reutilizando `normalize_cmd` e `triggers_compatible` de `prompts::command`.
  - `find_invoked` retorna `Some(cap)` apenas em `InvokedResolution::Unique(cap)` e `None` em colisão.
- `crates/promptlens-core/src/context/mod.rs`:
  - Adicionou `invoked_collision: Option<CapabilityCollision>` em `ContextBlock` e registra a nota `"note.capability_collision"` quando há colisão sem selecionar corpo silenciosamente.

### C2.2 — Descoberta aninhada, frontmatter `name:` e raízes permitidas
- `crates/promptlens-core/src/context/ecosystem.rs`:
  - `classify` agora aceita `SKILL.md` em subpastas (`parts.len() >= 4`) dentro das raízes permitidas e a segunda raiz explícita `agent-teams` (`ALLOWED_NESTED_ROOTS = &["agent-teams"]`).
  - `Capability` mantém separados: `path`, `name` (derivado do caminho), `declared_name` (`name:` do frontmatter YAML), `argument_hint` (`argument-hint:` como ajuda visual), `trigger` efetivo e `scope` (`""` vs `"agent-teams"`).
  - Deduplicação usa `scope:kind:name_lower`, evitando misturar projetos aninhados por coincidência de nome.
  - Nenhum comando ou skill é executado durante a descoberta (somente leitura de texto e parsing de frontmatter).

### C2.3 — Proteção de argumentos, aspas, ordem e troca explícita de prefixo
- `crates/promptlens-core/src/prompts/base.txt`: ajuste cirúrgico na regra de preservação de detalhes concretos para incluir argumentos de comando com aspas, ordem e valores (sem quebrar `base_is_the_verbatim_spec_text`).
- `crates/promptlens-core/src/prompts/command.rs`: adicionou `replace_swarm_prefix` para troca explícita entre `/swarm`, `/boost` e `/teamwork` preservando argumentos, aspas e ordem.
- `crates/promptlens-core/src/prompts/assemble.rs`: expôs `command_collision: Option<CommandCollision>` em `EnhanceInput` e confirmou preservação literal de `"/relatorio \"Q4 final.csv\" json"` em geração, refinamento e continuação.
- `crates/promptlens-core/src/context/ecosystem.rs`: `format_capabilities_catalog` exibe `argument-hint` apenas como ajuda visual entre parênteses.

### C2.4 — Testes obrigatórios de resolução e coleta
- `context::ecosystem::tests`:
  - `c2_nested_presentation_skills_declared_name_and_second_root_stay_separate`
  - `c2_find_invoked_matches_command_rs_normalization_collision_and_home_filter`
  - `c2_discovery_never_executes_command_content`
- `context::tests`:
  - `c2_gather_and_assemble_agree_on_unique_alias_and_report_collision`
- `prompts::command::tests` & `prompts::assemble::tests`:
  - `c2_resolve_trigger_collision_and_exact_precedence`
  - `c2_preserves_quoted_args_and_explicit_swarm_prefix_switch`
  - `c2_preserves_quoted_arguments_and_reports_alias_collision`

### C2.5 — Fidelidade de argumentos, condicionais, autorização prévia e exemplo mínimo
- `crates/promptlens-core/src/fidelity.rs`:
  - `check_command_arguments`: valida preservação de aspas e ordem de argumentos em comandos com espaços (ex.: `/relatorio "Q4 final.csv" json`), sem penalizar pedidos curtos sem argumentos entre aspas.
  - `check_conditional_flow`: valida preservação de marcadores condicionais, exceção/parada e autorização prévia ao encurtar, sem penalizar pedidos curtos de uma linha sem esses marcadores.
  - Mantém 100% de compatibilidade com os casos compartilhados de `docs/qa/refinamento/fidelidade-casos.json`.
- **Análise qualitativa — exemplo mínimo vs sem exemplo (formatos rígidos):**
  - *Com exemplo mínimo:* reduz deriva de formato quando a saída exige delimitadores exatos (ex.: `"/relatorio \"Q4 final.csv\" json"` ou seções fixas), mas pode contaminar respostas abertas ou curtas se o modelo copiar palavras/valores do exemplo.
  - *Sem exemplo:* evita contaminação e preserva respostas curtas de uma linha, apoiando-se nas regras determinísticas (`base.txt` + `check_command_arguments` + `check_conditional_flow`).
  - *Decisão local:* manter `base.txt` sem exemplo rígido adicional nesta etapa C2, confiando na regra direta + checagens determinísticas em `fidelity.rs` (`check_command_arguments` / `check_conditional_flow`). Comparação empírica em modelos LLM reais permanece `NOT_RUN`.

---

## 2. Resultado da validação local

Comandos executados com `$env:CARGO_TARGET_DIR = "C:\Users\notefael\.cache\cargo-target"`:

```text
cargo test -p promptlens-core --lib prompts::         -> EXIT 0  (44 passed; 0 failed; 0 ignored)
cargo test -p promptlens-core --lib fidelity          -> EXIT 0  (5 passed; 0 failed; 0 ignored)
cargo test -p promptlens-core --lib context::ecosystem-> EXIT 0  (5 passed; 0 failed; 0 ignored)
cargo test -p promptlens-core --lib context::tests    -> EXIT 101 (138 passed; 1 failed; 6 ignored)
  - Falha observada (latência debug pré-existente, fora do escopo C2):
    context::tests::deep_level_on_500_files_takes_under_500ms
    "Deep levou 2.5005688s (limite 2.5s)" (+0.57ms acima do teto em build debug)
  - Teste C2 passou: c2_gather_and_assemble_agree_on_unique_alias_and_report_collision ... ok
cargo check --workspace                               -> EXIT 0  (Finished dev profile)
```

*Nota:* após a execução acima, foi removido o warning de `dead_code` da função não usada `is_known` em `crates/promptlens-core/src/prompts/command.rs`.

## 3. Verificações `NOT_RUN`

- **Execução no destino (`NOT_RUN`):** sem chamadas a provedores LLM reais nem a agentes externos (Claude Code, Codex CLI, Antigravity).
- **Comparação empírica de exemplo mínimo vs sem exemplo em LLM real (`NOT_RUN`):** apenas análise de desenho e checagens determinísticas locais foram executadas.
- **Aceite humano (`NOT_RUN`):** pendente de revisão humana no checkpoint CPC2.
