# C0 — Linha de base Rust/Windows (C0.2, C0.3, C0.5)

- **Revisão base:** `9b4bc034` (`feat/composicao-c0-c5`)
- **Cliente:** Windows / Rust (`promptlens-core` + `promptlens-app`)
- **Data:** `2026-12-30`
- **Escopo:** Diagnóstico somente leitura antes das mudanças de C1–C5. Nenhum arquivo `.rs`, `.kt` ou `.toml` foi alterado.
- **Nota de caminho:** o arquivo `fidelity.rs` reside em `crates/promptlens-core/src/fidelity.rs` (não em `crates/promptlens-core/src/prompts/fidelity.rs`).

## Separação de estados de prova

| Camada | Estado | Detalhe / Motivo |
|---|---|---|
| **Prova local** | Concluída (estática + testes unitários) | Inspeção direta com `arquivo:linha` nos módulos Rust e execução dos testes unitários de `promptlens-core` (detalhes na seção 4). |
| **Execução no destino** | `NOT_RUN` | C0 é linha de base local somente leitura; nenhuma chamada a provedores LLM reais nem a agentes externos (Claude Code, Codex, Antigravity) foi executada. |
| **Aceite humano** | `NOT_RUN` | Aguarda consolidação das linhas de base Rust e Android e revisão humana no checkpoint CPC0. |

---

## 1. C0.2 — Gerador dedicado de skills e Editor comum

### 1.1 Gerador dedicado (`skills/enhance.rs` + `views/skills.rs`)

O parser `parse_skill_enhance_response` ([enhance.rs:450-523](../../../crates/promptlens-core/src/skills/enhance.rs#L450-L523)) lê as linhas de cabeçalho `[[SKILLS: ...]]`, `[[MOTIVO: ...]]`/`[[REASON: ...]]` e `[[AVISOS: ...]]`/`[[WARNINGS: ...]]` até `---`. Na extração de `[[SKILLS: ...]]` ([enhance.rs:469-484](../../../crates/promptlens-core/src/skills/enhance.rs#L469-L484)), o código faz `split(',')`, `trim()`, remove crases e descarta itens vazios ou `nenhuma`/`none` (case-insensitive), mas **não deduplica**, **não valida existência no catálogo** e **não restringe à seleção do usuário nem ao conjunto enviado em Auto**.

| ID | Revisão | Cliente | Entrada / Simulação | Esperado (pós-C1) | Observado (atual) | Arquivo:Linha | Estado de prova |
|---|---|---|---|---|---|---|---|
| C0.2-R1 | `9b4bc034` | Rust/Windows | Seleção manual `planejar`; resposta simulada `[[SKILLS: revisar-prompt, fantasma, planejar, planejar]]` + `---\n# Plano` | Manter apenas seleção válida/deduplicada (`planejar`) e sinalizar IDs inválidos/fora da seleção | `applied_skills` retorna `["revisar-prompt", "fantasma", "planejar", "planejar"]`; `fallback_applied` é ignorado porque `applied_skills` é `Some(...)`. A tela exibe literalmente `applied_skills.join(", ")` em `ui.skills_gen_applied`. | `skills/enhance.rs:469-484`, `519`, `536-567`; `views/skills.rs:1015-1021` | Prova local (estática) |
| C0.2-R2 | `9b4bc034` | Rust/Windows | Modo `Auto`; resposta simulada `[[SKILLS: nenhuma]]` (ou `none` / vazio) + `---\n# Resposta` | Indicar explicitamente que nenhuma skill foi aplicada | Parser retorna `Some(vec![])` -> `applied_skills = []`. Na UI, `if !result.applied_skills.is_empty()` oculta totalmente a linha `ui.skills_gen_applied` (sem confirmação explícita de seleção vazia). | `skills/enhance.rs:475-484`, `519`; `views/skills.rs:1015-1021` | Prova local (estática) |
| C0.2-R3 | `9b4bc034` | Rust/Windows | Resposta legada sem cabeçalhos `[[...]]` (apenas Markdown) | Preservar Markdown e deixar clara a proveniência (fallback vs retorno da IA) | `saw_header = false`, `applied_skills = None`, `body_start = None`. `prompt_markdown` recebe o texto inteiro (`trimmed`). `applied_skills` cai em `fallback_applied`: IDs selecionados em Manual/Combinado; `[]` em Auto. | `skills/enhance.rs:459-520`, `539-540` | Prova local (estática) |
| C0.2-R4 | `9b4bc034` | Rust/Windows | Modo `Auto` no gerador dedicado | Diferenciar resumo consultado de instrução completa aplicada | `summarize_catalog_for_auto` envia apenas `id`, `título`, `resumo` e nota de referência no bloco `catalogo_skills`, nunca o corpo completo de `skill.instructions`. | `skills/enhance.rs:177-190`, `325-327` | Prova local (estática) |
| C0.2-R5 | `9b4bc034` | Rust/Windows | Provedor ausente ou falha de chamada no gerador dedicado | Erro explícito sem texto fixo silencioso | Retorna `SkillEnhanceError::NoProvider`, `EmptyResponse`, `Cancelled` ou `ProviderFailed`. Sem fallback silencioso. | `skills/enhance.rs:543-574` | Prova local (estática + teste existente) |

### 1.2 Editor comum — 4 combinações (`prompts/mod.rs`, `prompts/assemble.rs`, `state/enhance.rs`, `state/ab_compare.rs`, `views/improve.rs`)

No editor comum, o fluxo **não usa** o cabeçalho `[[SKILLS: ...]]`: `resolve_improve_directives` ([state/enhance.rs:488-520](../../../crates/promptlens-app/src/state/enhance.rs#L488-L520)) constrói diretivas de sistema via `try_build_skill_system_directive` ([skills/enhance.rs:336-412](../../../crates/promptlens-core/src/skills/enhance.rs#L336-L412)) e `try_build_swarm_system_directive`. Seleção inválida falha visivelmente em vez de seguir silenciosamente (`state/tests.rs:7105-7123`).

| ID | Revisão | Cliente | Combinação (mesma intenção) | Prompt de sistema montado (`build_system_prompt`) | Rótulos na UI / estado (`active_*_directive_label`) | Arquivo:Linha | Estado de prova |
|---|---|---|---|---|---|---|---|
| C0.2-E1 | `9b4bc034` | Rust/Windows | **Ambos desligados** (`Off`, `Off`) | Sem `skill_directive`, sem `swarm_directive`, sem `SKILLS_WITH_SWARM_GUIDANCE`. Strings só com espaço são ignoradas como vazias. | `active_skill_directive_label() == None`; `active_swarm_directive_label() == None`. | `prompts/mod.rs:647-657`; `prompts/assemble.rs:451-455`; `state/ab_compare.rs:423-492` | Prova local (estática + testes existentes) |
| C0.2-E2 | `9b4bc034` | Rust/Windows | **Apenas skill** (ex.: `Manual(planejar)`, `Off`) | Inclui apenas `skill_directive`. Não inclui bloco de enxame nem `SKILLS_WITH_SWARM_GUIDANCE`. | Skill exibe `<ui.skills_improve_label> <título>` (ou `Automático`/`Auto` / lista unida com `" + "`). Enxame retorna `None`. | `prompts/mod.rs:653-657`; `skills/enhance.rs:336-412`; `state/ab_compare.rs:423-469` | Prova local (estática + testes existentes) |
| C0.2-E3 | `9b4bc034` | Rust/Windows | **Apenas enxame** (ex.: `Off`, `Manual(Boost)`) | Inclui apenas `swarm_directive` (sem `[[...]]`). Não inclui `SKILLS_WITH_SWARM_GUIDANCE`. Se houver `active_command`, adiciona regra para manter o comando inicial único. | Skill retorna `None`. Enxame exibe `<ui.swarm_improve_label> <título>` (ou `Automático`/`Auto` / lista unida com `" + "`). | `prompts/mod.rs:653-662`; `prompts/assemble.rs:457-460`, `466-468`; `state/ab_compare.rs:471-492` | Prova local (estática + testes existentes) |
| C0.2-E4 | `9b4bc034` | Rust/Windows | **Ambos ativos** (skill + enxame) | Ordem garantida: `skill_directive` → `swarm_directive` → `SKILLS_WITH_SWARM_GUIDANCE` (pede um único prompt integrado sem blocos duplicados). Prova apenas montagem, **não** obediência do modelo. | Ambos os rótulos aparecem de forma independente refletindo a **seleção ativa** no estado, não uma confirmação do que o modelo aplicou. | `prompts/mod.rs:603`, `653-657`; `prompts/assemble.rs:462-464`; `state/ab_compare.rs:423-492`; `state/tests.rs:7126-7171` | Prova local (estática + testes existentes); execução no destino `NOT_RUN` |

Observação: em `views/improve.rs:1532-1745`, as duas faixas de seleção (`skill` e `swarm`) operam de forma independente e não permitem esvaziar `Combined` ao desmarcar o último item; já `active_*_directive_label` retorna `None` defensivamente se `Combined(vec![])` for construído em estado.

---

## 2. C0.3 — Argumentos, dependências e controles

Referências: [EVIDENCIAS.md:58-75](../../roadmap/composicao/EVIDENCIAS.md#L58-L75), [base.txt](../../../crates/promptlens-core/src/prompts/base.txt), [system_base.txt](../../../crates/promptlens-core/src/prompts/system_base.txt), [assemble.rs](../../../crates/promptlens-core/src/prompts/assemble.rs) e [fidelity.rs](../../../crates/promptlens-core/src/fidelity.rs).

| ID | Revisão | Cliente | Aspecto / Caso | Tratamento em gerar / encurtar / continuar | Falha conhecida ou lacuna visível | Arquivo:Linha | Estado de prova |
|---|---|---|---|---|---|---|---|
| C0.3-1 | `9b4bc034` | Rust/Windows | Argumentos estruturados e aspas (ex.: `/relatorio "Q4 final.csv" json`) | **Gerar:** `split_lead_command` separa só o primeiro token e mantém `rest` literal; `base.txt:9` pede manter detalhes concretos (`names, paths, error messages, code, URLs, numbers`). **Encurtar/Refinar:** `request` original permanece em `<request>`. **Continuar:** `finish_continuation_output` garante comando inicial único e costura sobreposição na fronteira. | `fidelity.rs` extrai `Quoted` (≥3 chars) via `quoted_candidates`, mas `normalize` remove aspas nas pontas e `contains(&key)` valida só substring — não verifica preservação das aspas nem a **ordem** entre múltiplos argumentos. Não há gramática declarada de parâmetros. | `prompts/base.txt:9`; `prompts/command.rs:77-105`; `prompts/assemble.rs:107-179`; `fidelity.rs:332-345`, `584-605`, `881-887` | Prova local (estática) |
| C0.3-2 | `9b4bc034` | Rust/Windows | Dependências condicionais e ordem (ex.: validar CSV → se falhar, parar; se passar, prévia → publicar só após aprovação) | **Gerar:** `base.txt:15` reconhece tarefas com 2+ passos/ordem/ferramenta e pede lista na ordem do usuário. **Encurtar (`Style::Concise`):** `prompts/mod.rs:144-146` prioriza brevidade ("at most four lines... Brevity wins here"). **Continuar:** pede apenas o sufixo faltante. | `fidelity.rs` não possui `FindingKind` para condicional, sequência ou exceção (`FindingKind` só cobre `Path`, `Url`, `Number`, `Code`, `Quoted`, `Command`, `Prohibition`). Não há guarda automática contra colapso de ordem/condicionais ao encurtar. | `prompts/base.txt:15`; `prompts/mod.rs:144-146`; `fidelity.rs:274-282` | Prova local (estática) |
| C0.3-3 | `9b4bc034` | Rust/Windows | Autorização já concedida (ex.: "rode a migração em staging") | **Gerar/Encurtar:** `base.txt:19` instrui: "When the request itself approves an action ('run the migration on staging'), write it as approved." | `fidelity.rs` rastreia apenas `Prohibition` (ordens negativas em `fidelity.rs:801-878`). Não detecta perda de autorização concedida nem adição indevida de novo pedido de aprovação pelo LLM. | `prompts/base.txt:19`; `fidelity.rs:801-878` | Prova local (estática) |
| C0.3-4 | `9b4bc034` | Rust/Windows | Pedido de uma linha (curto / continuação de chat) | **Bare reply sem etapas:** `base.txt:14` instrui manter 1–2 frases, sem seções nem verificações extras. **Uma linha com passos/ferramenta:** `base.txt:15` vira prompt médio (6–12 linhas sem cabeçalhos). **Comando isolado sem anexos:** `assemble.rs:92-102` faz bypass sem chamar LLM. | Depende inteiramente da obediência do modelo; não há asserção determinística de comprimento/ausência de cabeçalhos em tempo de execução. | `prompts/base.txt:14-15`; `prompts/assemble.rs:92-102` | Prova local (estática) |
| C0.3-5 | `9b4bc034` | Rust/Windows | Prompt de sistema reutilizável (`OptimizationTarget::SystemPrompt`) | **Gerar:** usa `SYSTEM_BASE` (`system_base.txt`), adapta `Style::rule_for(SystemPrompt)` e omite dicas de tarefa de código (agent hint, SDD hint, catálogo de skills), salvo se houver `active_command`. **Refinar/Continuar:** mantém `SYSTEM_BASE` e ajusta o texto de `<previous_prompt>`. | Teste unitário em `assemble.rs:473-557` valida montagem; comportamento real de modelos em PT/EN segue `NOT_RUN`. | `prompts/system_base.txt:1-19`; `prompts/mod.rs:27-68`, `169-195`, `608-645`; `prompts/assemble.rs:473-557` | Prova local (estática + teste existente); execução no destino `NOT_RUN` |
| C0.3-6 | `9b4bc034` | Rust/Windows | Divergência coleta vs montagem para comando com separador | Montagem (`split_lead_command`) normaliza `- _ :` para `.`; coleta (`find_invoked`) compara literal case-insensitive. | `/frontend-polish x` com projeto declarando `/frontend:polish` é reconhecido na montagem sem carregar o corpo da capacidade na coleta. | `prompts/command.rs:42-75`; `context/mod.rs:762-769`; `context/ecosystem.rs:236-248` | Prova local (estática) |

---

## 3. C0.5 — Casos de descoberta C2 vs índice atual

Confronto entre [C2-COMANDOS.md](../../roadmap/composicao/C2-COMANDOS.md), [ecosystem.rs](../../../crates/promptlens-core/src/context/ecosystem.rs) e [command.rs](../../../crates/promptlens-core/src/prompts/command.rs).

| ID | Revisão | Cliente | Caso C2 | Esperado (pós-C2) | Observado (atual) | Arquivo:Linha | Estado de prova |
|---|---|---|---|---|---|---|---|
| C0.5-1 | `9b4bc034` | Rust/Windows | `SKILL.md` em subpastas aninhadas (ex.: `.claude/skills/grupo/sub/SKILL.md`) | Indexar dentro das raízes permitidas sem misturar escopos | `classify` exige `parts.len() == 4` (`<raiz>/skills/<nome>/SKILL.md`). Qualquer caminho com 5+ segmentos retorna `None` e é ignorado. | `context/ecosystem.rs:55-69` | Prova local (estática) |
| C0.5-2 | `9b4bc034` | Rust/Windows | 3 exemplos de `presentation` (`.claude/skills/presentation/<nome>/SKILL.md`) | Descoberta com identidade, origem e gatilho separados | Com 5 segmentos de caminho, **nenhum** dos 3 exemplos é indexado por `classify` (`parts.len() == 4`). | `context/ecosystem.rs:55-69` | Prova local (estática) |
| C0.5-3 | `9b4bc034` | Rust/Windows | Agente `time-agent.md` com frontmatter `name: time-agent-pkt` | Preservar nome declarado separado do nome do arquivo | `classify` usa apenas `stem(last)` do arquivo como `name` e `@<nome>` como `trigger`; não lê `name:` do frontmatter. Resultado atual: `time-agent` / `@time-agent`. | `context/ecosystem.rs:95-99` | Prova local (estática) |
| C0.5-4 | `9b4bc034` | Rust/Windows | Segunda raiz `agent-teams` (ex.: `agent-teams/.claude/skills/...`) | Suportar raízes permitidas explícitas sem colisão por nome | `classify` aceita somente `parts[0]` em `{.claude, .agents, .codex, .gemini}`. Qualquer caminho iniciado em `agent-teams/` retorna `None`. | `context/ecosystem.rs:61-99` | Prova local (estática) |
| C0.5-5 | `9b4bc034` | Rust/Windows | `/frontend-polish` quando projeto declara `/frontend:polish` | Coleta e montagem resolvem exatamente a mesma capacidade | **Divergência confirmada:** `command.rs` normaliza `- _ :` → `.` e reconhece `/frontend-polish`; `ecosystem::find_invoked` faz `eq_ignore_ascii_case` literal e **não encontra** `/frontend:polish`. | `prompts/command.rs:42-75`; `context/ecosystem.rs:236-248`; `context/mod.rs:762-769` | Prova local (estática) |
| C0.5-6 | `9b4bc034` | Rust/Windows | Colisões de aliases (ex.: duas origens com mesmo nome ou aliases que colidem após normalização) | Sem desempate silencioso; exibir origens em colisão | `discover_capabilities_with_mask` ordena por `priority` (0..3) e descarta duplicatas silenciosamente via `HashSet` por `kind:name_lower`. `is_known` (`any()`) e `find_invoked` (`find()`) retornam apenas o primeiro match sem aviso. | `context/ecosystem.rs:178-186`, `246-247`; `prompts/command.rs:58-75` | Prova local (estática) |
| C0.5-7 | `9b4bc034` | Rust/Windows | Comando isolado (ex.: `/speckit.implement`, `$tdd`) | Reconhecer e manter sem chamar modelo quando sem anexos | `is_bare_command` detecta comando isolado; `build_enhance_input` retorna `bypass: Some(trimmed)` quando não há anexos, refinamento nem continuação. | `prompts/command.rs:107-112`; `prompts/assemble.rs:92-102` | Prova local (estática + teste existente) |
| C0.5-8 | `9b4bc034` | Rust/Windows | Comando desconhecido (ex.: `/unknown algo`) | Com lista lida, tratar como texto comum | Com `list_read == true`, `split_lead_command` retorna `None` para qualquer comando fora de `BUILT_IN_SWARM_COMMANDS` e `is_known`. Com `list_read == false`, aceita `TOOL_NAMESPACED` ou `COLON_NAMESPACED` sem extensão de arquivo. | `prompts/command.rs:84-105` | Prova local (estática + teste existente) |
| C0.5-9 | `9b4bc034` | Rust/Windows | `$skill` vs variáveis como `$HOME` | Mesmo filtro de caixa/identificador na montagem e na coleta | `command.rs` exige `SKILL_NAME` (`^[a-z][a-z0-9-]*$`) ao cruzar `$` com `/`, rejeitando `$HOME`. Porém `ecosystem::find_invoked` converte qualquer `$rest` para `/rest` e compara `eq_ignore_ascii_case`, podendo casar `$HOME` com `/home` se existir. | `prompts/command.rs:70-72`; `context/ecosystem.rs:238-241` | Prova local (estática) |

---

## 4. Prova local executável (`cargo test`)

Comandos executados (respeitando `CARGO_TARGET_DIR`):

```powershell
Set-Location C:\Users\notefael\projetos\prompt-lens
cargo test -p promptlens-core --lib skills::enhance
cargo test -p promptlens-core --lib context::
cargo test -p promptlens-core --lib prompts::
```

```text
1) cargo test -p promptlens-core --lib skills::enhance   [exit 0]
   running 8 tests
   test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 1027 filtered out; finished in 0.01s

2) cargo test -p promptlens-core --lib context::         [exit 101]
   running 180 tests
   test result: FAILED. 173 passed; 1 failed; 6 ignored; 0 measured; 855 filtered out; finished in 21.13s
   Falha observada (limite de latência em build debug):
     context::secrets::zero_copy_tests::benchmark_regression_guards_and_corpus_latency
     crates\promptlens-core\src\context\secrets.rs:2079:13:
     redact_file_with_entries (config.toml) median 1741.14 ms exceeded budget 1500.00 ms on 3946448 bytes
   Nota: os testes de `context::ecosystem` passaram.

3) cargo test -p promptlens-core --lib prompts::         [exit 0]
   running 41 tests
   test result: ok. 41 passed; 0 failed; 0 ignored; 0 measured; 994 filtered out; finished in 0.99s
```

Os testes cobrem a lógica existente de `skills::enhance`, `context::` e `prompts::`. Eles **não** provam obediência de modelos LLM externos nem resolvem os desvios documentados em C0.2, C0.3 e C0.5 (ex.: `applied_skills` não filtrado, `find_invoked` sem normalização de separadores, `classify` restrito a 4 segmentos).

---

## 5. Fora de escopo / `NOT_RUN`

- **Execução no destino (`NOT_RUN`):** nenhuma chamada a modelos LLM reais nem a agentes externos (Claude Code, Codex CLI, Antigravity) foi realizada nesta etapa C0.
- **Aceite humano (`NOT_RUN`):** revisão de critérios CPC0 pendente após conclusão dos baselines Rust e Android.
- **Paridade Android (`NOT_RUN` aqui):** coberta pelo worker Android separado; este relatório documenta exclusivamente o cliente Windows/Rust.
