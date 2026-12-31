# Fase C3 — Android/Kotlin (C3.1 a C3.6 + CPC3)

- **Branch**: `feat/composicao-c0-c5`
- **Worker**: `c3-android`
- **Escopo**: `android/app/src/main/java/io/github/playertwo1/promptlens/skills/`, `android/app/src/test/java/io/github/playertwo1/promptlens/skills/`, `docs/qa/composicao/C3/android-c3.md`

## Resumo das mudanças

### C3.1 — Metadados separados + retrocompatibilidade
- Em `Skill.kt`:
  - Adicionados `SkillUsageForm` e `SkillReference`.
  - Adicionados campos opcionais com defaults retrocompatíveis em `Skill`: `whenToUse`, `whenNotToUse`, `inputs`, `outputs`, `conflictsWith`, `userInvocable`, `modelSelectable`, `agentPreload`, `supportedTargets`, `pathPatterns`, `scope`, `references`.
  - Propriedade `visibleSummary` separa resumo visível de condições de uso, contraexemplos e contrato.
  - Propriedade explícita `grantsToolPermissions: Boolean = false`.
- Em `SkillCatalog.kt`:
  - `SkillFileCodec` persiste os novos campos apenas quando diferem do padrão e decodifica `skills.json` legados sem exigir nenhum campo novo.
  - `SkillFileParser` lê as chaves opcionais de cabeçalho (`when-to-use`, `when-not-to-use`, `inputs`, `outputs`, `conflicts-with`, `user-invocable`, `model-selectable`, `agent-preload`, `supported-targets`/`targets`, `path-patterns`/`paths`, `scope`) sem buscar links externos nem executar scripts.
  - Origem, versão e `digest` (16 hex SHA-256 LF) permanecem intactos; os textos `instructions` das 8 skills embutidas foram preservados byte a byte para manter paridade de digest com Rust e não invalidar conversas fixadas.

### C3.2 — Filtro por escopo, destino e forma de uso
- Em `SkillActivation.kt`:
  - `SkillActivationContext` + `SkillActivation.filterForContext` aplicam, antes da seleção: usabilidade (`usableForPrompt`), forma de uso (`UserInvocable`, `ModelSelectable`, `AgentPreload`), destino (`supportedTargets`), escopo (`scope`) e padrões glob de caminho (`matchPathPattern`, suportando `**`, `*`, `?`).
  - Cada exclusão registra `ExcludedSkill(id, name, reason)`.
  - Metadados de ferramentas nunca concedem permissões (`grantsToolPermissions == false`).

### C3.3 — Lista curta local e comparação congelada
- `SkillShortlistRanker.rank` executa ranking determinístico local com:
  - Menção explícita a ID/nome, compatibilidade com `whenToUse`, penalidade forte por `whenNotToUse`, sobreposição com `visibleSummary` e `outputs`.
  - Opção válida de "nenhuma skill" (`noneRecommended = true` abaixo do limiar mínimo).
  - Orçamento de resumo (`summaryBudgetChars`) registrando explicitamente itens omitidos em `omittedForBudget`.
- Conjunto congelado validado em `SkillActivationTest.c3_3_frozenComparisonShortlistOutperformsSummaryOnlyAcrossEightSkillsAndNone`:
  - **13 casos**: 8 positivos (1 por skill embutida), 3 negativos ("nenhuma skill") e 2 ambíguos com contraexemplo explícito.
  - Resultado da shortlist: **3/3 acertos de "nenhuma"**, **0 falsos positivos** nos negativos, **0 omissões** nos positivos/ambíguos, e **menor tamanho de contexto** que o envio do resumo completo das 8 skills (`shortlistTotalChars < summaryTotalChars`).

### C3.4 — 8 skills embutidas revisadas + conflitos em Combinado
- As 8 `BuiltInSkills` receberam `description`, `whenToUse`, `whenNotToUse`, `inputs`, `outputs` e `conflictsWith` alinhados a `EVIDENCIAS.md#6`, mantendo `instructions` e `digest` intactos para compatibilidade com Rust:
  - `questionario` ↔ `grill-me`
  - `brainstorm` ↔ `avaliar-ideia`
  - `investigar-bug` ↔ `planejar`
  - `avaliar-ideia` ↔ `planejar`
  - `revisar-prompt` ↔ `revisar-qualidade`
- `SkillConflictAnalyzer.analyze` em modo `Combined` (`SkillPromptEnhancer.kt`):
  - Define **1 responsável principal por entrega** (`primaryOwners`).
  - Funde **checagens repetidas** (`mergedChecks`).
  - Reporta **conflitos explícitos** (`conflicts`) e avisos.
  - Inclui regra obrigatória no prompt de sistema: restrição explícita do usuário sempre prevalece.

### C3.5 — Exemplos e referências textuais sob demanda
- `SkillReferenceSelector.select` + integração opcional em `SkillDynamicPromptBuilder.build(includeReferences = true, referenceBudgetChars = ...)`:
  - Seleciona referências textuais relevantes dentro do orçamento conjunto.
  - Reporta explicitamente cada referência omitida em `omittedMaterials` e `warnings`.
  - Substitui URLs externas (`http://`, `https://`, `file://`, `ftp://`) por `[link-externo-nao-buscado]` — nunca busca links nem executa scripts.

### C3.6 — Diagnóstico local confrontado com `ATALHOS.md`
- Implementado `SkillCatalogDiagnostics.inspect` detectando:
  - `Missing`, `DuplicateId`, `DuplicateName`, `Conflict`, `LegacyMetadata`, `ExternalToolReferenceOnly`, `Blocked`, `TargetIncompatible`, `TargetUnknown`.
- **Decisão frente a `docs/qa/contexto/ATALHOS.md`**:
  - *Auditar catálogo (ausência/duplicação)*: implementado como **diagnóstico local** (`SkillCatalogDiagnostics.inspect`), sem criar nova skill (não há equivalente em `ATALHOS.md` e o gatilho é estrutural/local).
  - *Revisar compatibilidade com destino*: implementado como **diagnóstico local** (`compatibilityBySkillId` + `TargetIncompatible`/`TargetUnknown`), sem conceder ferramentas nem criar nova skill.
  - *Revisar passagem entre etapas*: não criada nova skill; `ATALHOS.md` já mapeia `S23` como extensão de `planejar` (`ctx-rotina`), evitando duplicação no catálogo.

## Separação de provas (CPC3)

### Prova local — PASS
Comando executado em `C:\Users\notefael\projetos\prompt-lens\android` com `ANDROID_HOME=C:\Users\notefael\AppData\Local\Android\Sdk`:
```powershell
.\gradlew.bat :app:testDebugUnitTest --tests "*Skill*" --no-daemon
```
Resultado: **BUILD SUCCESSFUL in 4m 55s** — **64/64 testes PASS (0 falhas, 0 erros, 0 ignorados)**.

| Suíte | Testes | Falhas | Erros | Ignorados |
|---|---:|---:|---:|---:|
| `PayloadBuilderTest` | 1 | 0 | 0 | 0 |
| `InstructionOriginsTest` | 1 | 0 | 0 | 0 |
| `InterviewTest` | 1 | 0 | 0 | 0 |
| `SkillActivationTest` | 7 | 0 | 0 | 0 |
| `SkillCatalogTest` | 8 | 0 | 0 | 0 |
| `SkillLongTextTest` | 3 | 0 | 0 | 0 |
| `SkillPromptEnhancerTest` | 13 | 0 | 0 | 0 |
| `SkillSectionsTest` | 8 | 0 | 0 | 0 |
| `SkillSessionsTest` | 18 | 0 | 0 | 0 |
| `SkillDynamicStateTest` | 4 | 0 | 0 | 0 |

### Execução no destino — NOT_RUN
- **Motivo**: fora do escopo desta etapa local (`c3-android`); validação feita exclusivamente via testes unitários JVM em `:app:testDebugUnitTest`, sem envio real a provedor/emulador.

### Aceite humano — NOT_RUN
- **Motivo**: aguardando revisão humana da prévia, textos das 8 skills e decisão final do gate CPC3 pelo coordenador/usuário.
