# C1 — Seleção verificável de skills (Rust/Windows)

- **Revisão base:** `652cf0e5` (`feat/c1-selecao`)
- **Cliente:** Windows / Rust (`promptlens-core` + `promptlens-app`)
- **Data:** `2026-12-30`
- **Escopo:** Implementação de C1.1 a C1.4 e evidências unitárias de CPC1. Nenhum arquivo em `android/` ou `docs/roadmap/` foi alterado.

## Separação de estados de prova

| Camada | Estado | Detalhe / Motivo |
|---|---|---|
| **Prova local** | Concluída | `cargo test -p promptlens-core --lib skills::` (94 passed, 0 failed) e `cargo check --workspace` (exit 0), respeitando `CARGO_TARGET_DIR=C:\Users\notefael\.cache\cargo-target`. |
| **Execução no destino** | `NOT_RUN` | Nenhuma chamada a provedor LLM real nem a agente externo (Claude Code, Codex, Antigravity) foi executada nesta etapa. |
| **Aceite humano** | `NOT_RUN` | Aguarda revisão visual na janela Windows (incluindo restauração de prévia) e validação humana do checkpoint CPC1. |

---

## 1. Alterações realizadas

- **`crates/promptlens-core/src/skills/enhance.rs`**
  - **C1.1:** Adicionados `SkillProvenance` (`SuggestedFromSummary`, `InstructionsIncluded`, `InvocationConfirmed`), `SkillEligibleSet` (`ids` + `provenance`) e os campos `provenance` e `header_present` (com `#[serde(default)]`) em `SkillEnhanceResult`. Adicionado `build_skill_enhance_prompt_with_context` para capturar o conjunto elegível efetivamente incluído na requisição (IDs resolvidos/enviados e se instruções completas ou apenas resumo foram enviados). O formato `[[SKILLS: ...]]` / `[[MOTIVO: ...]]` / `[[AVISOS: ...]]` / `---` foi preservado.
  - **C1.2:** Adicionado `parse_skill_enhance_response_for_mode` (com `parse_skill_enhance_response` delegando a ele por compatibilidade):
    - `Manual` e `Combined`: preservam a seleção resolvida deduplicada na ordem original, descartam alegações fora dela e adicionam aviso local em divergência/omissão.
    - `Auto`: aceita lista vazia válida (`nenhuma`, `none`, vazio), filtra pelo conjunto efetivamente enviado e deduplica na ordem original.
    - `Off`: nunca atribui skill e avisa localmente se o modelo alegar alguma.
    - Separa explicitamente ausência de cabeçalho (`header_present == false`, resposta legada preservando o Markdown e fallback aplicável) de uma lista vazia válida (`header_present == true` e `applied_skills.is_empty()`).
  - **C1.3:** O parser/gerador nunca emite `SkillProvenance::InvocationConfirmed`; distingue `SuggestedFromSummary` (`Auto`) de `InstructionsIncluded` (`Manual`/`Combined`).
  - **Zero chamadas extras:** `enhance_with_skills` realiza exatamente uma chamada ao provedor com o contexto elegível já construído.
- **`crates/promptlens-app/src/i18n/skills.rs`**
  - Novas chaves PT-BR/EN: `ui.skills_gen_provenance`, `ui.skills_gen_prov_summary`, `ui.skills_gen_prov_included`, `ui.skills_gen_prov_confirmed`, `ui.skills_gen_none_applied`, `ui.skills_gen_header_missing`.
- **`crates/promptlens-app/src/views/skills.rs`**
  - **C1.4:** Helpers `provenance_key` e `applied_skills_display` exibem as skills sanitizadas (ou estado explícito de lista vazia válida vs cabeçalho ausente/legado), nível de evidência (`Sugerida pelo resumo` / `Instruções incluídas` / `Invocação confirmada pelo destino`) e avisos locais sem apagar o Markdown do editor.
  - Editor comum (`improve`) mantido intacto, sem exigir cabeçalho `[[SKILLS: ...]]`.

---

## 2. Matriz CPC1 (Prova local)

| Caso | Entrada / Simulação | Esperado | Observado | Teste / Evidência |
|---|---|---|---|---|
| **CPC1-1** | Seleção manual `planejar`; resposta `[[SKILLS: revisar-prompt, fantasma, planejar, planejar]]` + `---\n# Plano final\n\n- Passo 1` | Apenas `planejar`, aviso local para descartadas, Markdown preservado, `InstructionsIncluded`, 1 chamada ao provedor | Conforme esperado | `cpc1_manual_discards_extra_and_phantom_ids_with_warning_and_preserves_markdown` (`ok`) |
| **CPC1-2** | Modo `Combined` `[planejar, revisar-prompt, planejar]`; resposta `[[SKILLS: planejar, fantasma]]` | Preserva `[planejar, revisar-prompt]` na ordem original, descarta `fantasma`, avisa omissão de `revisar-prompt`, preserva Markdown | Conforme esperado | `cpc1_combined_preserves_resolved_order_and_warns_on_omission` (`ok`) |
| **CPC1-3** | Modo `Auto`; resposta `[[SKILLS: nenhuma]]`, `none` ou vazio | 0 atribuições, `header_present = true`, `provenance = None`, sem aviso de divergência | Conforme esperado | `cpc1_auto_empty_is_valid_and_distinct_from_legacy_missing_header` (`ok`) |
| **CPC1-4** | Modo `Auto`; resposta legada sem cabeçalho `[[SKILLS: ...]]` | Markdown preservado, `header_present = false`, 0 atribuições, aviso local | Conforme esperado | `cpc1_auto_empty_is_valid_and_distinct_from_legacy_missing_header` (`ok`) |
| **CPC1-5** | Modo `Auto`; resposta `[[SKILLS: revisar-prompt, fantasma, planejar, revisar-prompt]]` | `[revisar-prompt, planejar]` deduplicado na ordem, `SuggestedFromSummary` (nunca `InvocationConfirmed`), aviso para `fantasma` | Conforme esperado | `cpc1_auto_filters_unknown_ids_dedupes_and_uses_summary_provenance` (`ok`) |
| **CPC1-6** | Modo `Off`; resposta `[[SKILLS: planejar]]` | 0 atribuições, `provenance = None`, aviso local | Conforme esperado | `cpc1_off_mode_never_attributes_skills_and_warns_if_model_claims_them` (`ok`) |
| **CPC1-7** | Modo `Manual(planejar)`; resposta legada sem cabeçalho | Markdown preservado, fallback `[planejar]`, `header_present = false`, `InstructionsIncluded`, aviso local | Conforme esperado | `cpc1_legacy_manual_without_header_preserves_markdown_and_selected_fallback` (`ok`) |
| **CPC1-8** | UI `views/skills.rs`: distinção visual entre vazio válido, legado sem cabeçalho e níveis de proveniência | Textos distintos e chaves i18n corretas | Compilado via `cargo check --workspace`; teste unitário `provenance_and_applied_display_distinguish_empty_legacy_and_evidence` adicionado | `cargo check --workspace` (`exit 0`) |

---

## 3. Comandos executados

```powershell
$env:CARGO_TARGET_DIR = "C:\Users\notefael\.cache\cargo-target"
Set-Location C:\Users\notefael\.t3\scratch\wt-promptlens-c1
cargo test -p promptlens-core --lib skills::
cargo check --workspace
```

```text
cargo test -p promptlens-core --lib skills::  [exit 0]
test result: ok. 94 passed; 0 failed; 0 ignored; 0 measured; 947 filtered out; finished in 0.36s

cargo check --workspace                       [exit 0]
Finished `dev` profile [unoptimized + debuginfo] target(s) in 7m 19s
```

---

## 4. `NOT_RUN`

- **Execução no destino (`NOT_RUN`):** sem chamadas reais a modelos LLM ou agentes externos.
- **Aceite humano (`NOT_RUN`):** inspeção interativa da tela dedicada Windows e restauração de prévia pendente no checkpoint CPC1.
- **Execução de testes unitários de `promptlens-app` (`NOT_RUN`):** apenas `cargo check --workspace` foi executado conforme solicitado; o teste `views::skills::tests::provenance_and_applied_display_distinguish_empty_legacy_and_evidence` foi compilado/escrito mas não executado separadamente.
