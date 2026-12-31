# C0 — Linha de base Android/Kotlin (C0.2 e C0.5)

- **Branch:** `feat/composicao-c0-c5`
- **Revisão base:** `9b4bc034`
- **Plataforma:** Android / Kotlin (`android/core` e `android/app`)
- **Escopo:** Registro somente leitura do comportamento atual antes das mudanças de C1–C5. Nenhum arquivo `.kt`, `.rs` ou `.gradle.kts` foi alterado.

---

## Separação de provas

| Categoria | Estado | Evidência / Motivo |
|---|---|---|
| **Prova local** | **PASS** (parcial — somente `:core:test` executado; demais itens por inspeção estática de código) | `Set-Location C:\Users\notefael\projetos\prompt-lens\android; .\gradlew.bat :core:test` → `BUILD SUCCESSFUL in 24s` (`6 actionable tasks: 6 up-to-date`, Gradle 9.3.1). Testes unitários de `:app` (`testDebugUnitTest`) não foram executados nesta fatia. |
| **Execução no destino** | **NOT_RUN** | Emulador/dispositivo Android não iniciado nesta sessão; tarefa restrita a linha de base documental. |
| **Aceite humano** | **NOT_RUN** | Depende de revisão visual/funcional em aparelho ou emulador após C1–C5. |

---

## C0.2 (Android) — Gerador dedicado de Skills vs Editor comum

### (a) Gerador dedicado de Skills (`SkillPromptEnhancer.kt`)

Arquivos principais:
- [`SkillPromptEnhancer.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/skills/SkillPromptEnhancer.kt)
- [`SkillCatalogScreens.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/ui/skills/SkillCatalogScreens.kt) (`SkillDynamicGeneratorSection`)
- [`PromptEnvelopeSupport.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/editor/PromptEnvelopeSupport.kt)
- [`SwarmPromptEnhancer.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/swarm/SwarmPromptEnhancer.kt) (para contraste)

No gerador dedicado (`SkillPromptEnhancer.enhance`, linhas 409–471), o texto retornado pelo provedor passa por `SkillDynamicPromptBuilder.parseResponse` (linhas 189–243):

```kotlin
val parsedIds = PromptEnvelopeSupport.splitHeaderList(
    SKILLS_HEADER.find(headerPart)?.groupValues?.get(1),
    ",",
)
val appliedIds = when (mode) {
    is SkillSelectionMode.Auto -> parsedIds
    is SkillSelectionMode.Manual, is SkillSelectionMode.Combined ->
        if (parsedIds.isNotEmpty()) parsedIds else resolvedSkills.map { it.id }
    SkillSelectionMode.Off -> emptyList()
}
```

#### Matriz de comportamento esperado vs observado (`parseResponse`)

| Cenário simulado | Arquivo:linha | Esperado (contrato alvo) | Observado no código atual (`9b4bc034`) |
|---|---|---|---|
| **Manual `planejar` recebendo `SKILLS: revisar-prompt, fantasma, planejar, planejar`** | `SkillPromptEnhancer.kt:204-215` | Deduplicar IDs, descartar `fantasma` (inexistente) e respeitar a seleção manual (`planejar`) ou sinalizar divergência. | **Sem `.distinct()` e sem validação contra `availableSkills` ou `resolvedSkills`.** `parsedIds` não é vazio, então `appliedSkillIds` retorna literalmente `["revisar-prompt", "fantasma", "planejar", "planejar"]`. *(Contraste: `SwarmDynamicPromptBuilder.parseResponse` em `SwarmPromptEnhancer.kt:153-160` valida via `SwarmTemplateId.fromWireName`, aplica `.distinct()` e força `mode.templates()` fora de `Auto`.)* |
| **Auto com `SKILLS:` vazio ou `nenhuma`** | `SkillPromptEnhancer.kt:204-215, 237`; `PromptEnvelopeSupport.kt:34-47` | Retornar `appliedSkillIds = []` e motivo explícito de não aplicação. | `splitHeaderList` filtra tokens vazios e `NONE_WORDS` (`nenhum`/`nenhuma`/`none`), produzindo `parsedIds = []` e `appliedSkillIds = []`. Se `MOTIVO:` também estiver ausente, `rationale` cai no fallback genérico `"Seleção automática concluída pela IA."` (`SkillPromptEnhancer.kt:237`). |
| **Resposta legada sem cabeçalho (`PROMPT:` ausente)** | `SkillPromptEnhancer.kt:200-202, 210-238` | Preservar o corpo como Markdown e inferir apenas o que foi de fato resolvido. | `promptMatch` é `null` → `headerPart = ""` e `bodyPart = clean`. Logo `parsedIds = []`, `rationale = ""`, `extraWarnings = []`. Em **Manual/Combined**, `appliedSkillIds` cai para `resolvedSkills.map { it.id }` (`:213`). Em **Auto**, `appliedSkillIds = []`. `rationale` recebe fallback por modo (`:228-238`). |
| **Input com duplicatas no modo Combined** | `SkillPromptEnhancer.kt:95` | Deduplicar antes de montar o prompt. | `mode.skillIds.distinct()` já deduplica **na entrada** de `build(...)`, mas **não** deduplica a resposta em `parseResponse(...)`. |
| **Exibição na UI do gerador dedicado** | `SkillCatalogScreens.kt:213-250, 396-410` | Exibir IDs aplicados sanitizados e avisos. | `SkillGeneratedOutput` guarda `appliedSkillIds`, `rationale` e `warnings`, mas a seção de resultado renderiza `rationale`, `warnings` e `editableMarkdown` — **`appliedSkillIds` não é renderizado como chips/rótulo** na saída. |

> **Observação de cobertura de teste:** [`SkillPromptEnhancerTest.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/test/java/io/github/playertwo1/promptlens/skills/SkillPromptEnhancerTest.kt) (linhas 1–185) testa `manual`, `combined`, `auto` válido, redação e falhas, mas **não** cobre resposta com IDs repetidos, inexistentes (`fantasma`), fora da seleção, Auto vazio ou resposta legada sem cabeçalho.

---

### (b) Editor comum — as 4 combinações (mesma intenção)

Arquivos principais:
- [`PayloadBuilder.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/editor/PayloadBuilder.kt)
- [`EditorPanel.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/ui/editor/EditorPanel.kt)
- [`EditorSwarmSelector.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/ui/editor/EditorSwarmSelector.kt)
- [`ResultContent.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/ui/editor/ResultContent.kt)
- [`EditorSession.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/editor/EditorSession.kt)

A montagem do prompt no editor comum passa por `PayloadBuilder.build` (`PayloadBuilder.kt:204-266`) → `resolveDirectives` (`:371-397`) → `mergeSystemDirectives` (`:399-403`).

| Combinação | Prompt final (`system` / `bypass`) | Rótulos (editor e resultado) |
|---|---|---|
| **1. Apenas Skill** (`skillSelection != Off`, `swarmSelection == Off`) | `system` = `baseEnvelope.system` + `SkillDynamicPromptBuilder.resolveSystemDirective(...)` (`includeResponseContract = false`, sem `SKILLS:/MOTIVO:/PROMPT:`). `HARMONY_DIRECTIVE` **não** é incluída (`directives.size == 1`, `PayloadBuilder.kt:238`). `forceNoBypass = true` (`:232`). Se skill Manual/Combined faltar ou estiver vazia, bloqueia com `FailureReason.SkillUnavailable` (`:387`). | **Editor completo (`!compact`):** seletor `EditorSkillSelector` ativo (`EditorPanel.kt:412-416`), `EditorSwarmSelector` em `Off`. **Balão (`compact`):** chip `CompactActiveDirectivesChip` exibe `Skills: <nome/Auto/Combinado>` (`EditorPanel.kt:533-614`). **Origins/Resultado:** `buildOrigins` (`PayloadBuilder.kt:269-299`) **não** registra a skill dinâmica; `ResultContent.kt:174` exibe apenas `sourceLabel(result.source)` (conta/provedor). |
| **2. Apenas Enxame** (`skillSelection == Off`, `swarmSelection != Off`) | `system` = `baseEnvelope.system` + `SwarmDynamicPromptBuilder.resolveSystemDirective(mode, activeCommand)` (`PayloadBuilder.kt:390-395`). `HARMONY_DIRECTIVE` **não** é incluída. `forceNoBypass = true` (`:232`). Se `Combined` vazio, bloqueia com `FailureReason.SwarmUnavailable` (`:394`). | **Editor completo:** `EditorSwarmSelector` ativo (`EditorPanel.kt:422`), `EditorSkillSelector` em `Off`. **Balão (`compact`):** chip exibe `Enxame: <título/Auto/Combinado>`. **Origins/Resultado:** `buildOrigins` **não** registra o enxame dinâmico; `ResultContent.kt:174` exibe apenas `sourceLabel(result.source)`. |
| **3. Ambos ativos** (`skillSelection != Off`, `swarmSelection != Off`) | `system` = `baseEnvelope.system` + diretiva de Skill + diretiva de Enxame + `HARMONY_DIRECTIVE` (`PayloadBuilder.kt:238-239, 412-413`: *"Skills e Enxame estão ativos juntos. Entregue um único prompt final..."*). `forceNoBypass = true` (`:232`). | **Editor completo:** ambos os seletores ativos em seções independentes (`EditorPanel.kt:405-425`). **Balão (`compact`):** chip junta ambos com `" · "` (`Skills: ... · Enxame: ...`, `EditorPanel.kt:613`). **Origins/Resultado:** `buildOrigins` continua **sem** registrar nenhum dos dois; `ResultContent.kt:174` exibe apenas `sourceLabel(result.source)`. |
| **4. Ambos desligados** (`skillSelection == Off`, `swarmSelection == Off`) | `directives` vazio, sem `HARMONY_DIRECTIVE`. `system` = apenas `baseEnvelope.system` (estilo, estrutura opcional, regras ativas). `forceNoBypass = false` (`PayloadBuilder.kt:232`), permitindo bypass de comando puro sem anexos. | **Editor completo:** ambos em `Off`. **Balão (`compact`):** `formatCompactDirectivesSummary` retorna `null` (chip oculto, `EditorPanel.kt:613`). **Origins/Resultado:** `buildOrigins` inclui `editor:<mode>`, opcional `structure:<id>` e `ruleOrigins`. `ResultContent.kt:174` exibe apenas `sourceLabel(result.source)`. |

---

## C0.5 (Android) — Origens de contexto e descoberta de Skills/comandos

### Origens que realmente existem no Android

| Origem | Onde existe | Papel atual |
|---|---|---|
| **Skills embutidas (`BuiltInSkills`)** | [`Skill.kt:60-215`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/skills/Skill.kt#L60) | 8 skills próprias (`questionario`, `grill-me`, `brainstorm`, `avaliar-ideia`, `investigar-bug`, `planejar`, `revisar-prompt`, `revisar-qualidade`). |
| **Skills importadas (`skills.json`)** | [`SkillCatalog.kt:71-299`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/skills/SkillCatalog.kt#L71) | Importação manual de arquivo `SKILL.md` via Storage Access Framework (`OpenDocument`), salva localmente em `skills.json`. Apenas texto; ferramentas/scripts citados geram `SkillBlock.NeedsTools` / `HasScripts` e aviso, nunca execução. |
| **Regras do usuário/projeto (`Rule`)** | [`InstructionOrigins.kt:220-310`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/skills/InstructionOrigins.kt#L220); [`PayloadBuilder.kt:217-223`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/editor/PayloadBuilder.kt#L217) | Resolvidas por `InstructionResolver.resolveRules` com escopo global ou por projeto (`projectId`). |
| **Estruturas embutidas (`builtInStructures`)** | [`PayloadBuilder.kt:207, 282-292`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/editor/PayloadBuilder.kt#L207); [`ModesContent.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/ui/editor/ModesContent.kt) | Seções estruturadas opcionais (`brief`, `steps`, `spec`, `plan`) registradas em `origins`. |
| **Anexos e área de transferência** | [`EditorPanel.kt:140-156, 290-322`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/ui/editor/EditorPanel.kt#L140); [`AttachmentReader.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/editor/AttachmentReader.kt) | Arquivos `text/*`, `application/json`, `application/xml` selecionados por gesto ou texto colado. |
| **Comandos iniciais reconhecidos (`Command.kt`)** | [`Command.kt:64-85`](file:///C:/Users/notefael/projetos/prompt-lens/android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/Command.kt#L64) | Comandos embutidos `/swarm`, `/boost`, `/teamwork` sempre aceitos; padrões namespaced (`speckit.*`, `openspec.*`, `bmad.*`, `ecc.*`, `impeccable.*`, `ns:nome`) quando `listRead == false`. |
| **Dicas SDD / catálogo de skills em `Prompts.kt`** | [`Prompts.kt:190-275, 298-325`](file:///C:/Users/notefael/projetos/prompt-lens/android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/Prompts.kt#L190) | `sddPhaseHint(...)` e `swarmCommandGuidance(...)` ativos. `SKILLS_CATALOG_GUIDANCE` existe no `core` (`Prompts.kt:238-239`), mas `PayloadBuilder.kt` **não** passa `hasSkillsCatalog = true` (não há descoberta de catálogo instalado no filesystem do Android). |

### Itens exclusivos do cliente Windows/Rust (`N/A` no Android)

| Origem (Windows/Rust) | Classificação no Android | Justificativa |
|---|---|---|
| Descoberta de skills/comandos em filesystem local e subpastas de repositório (ex.: `.claude/`, `.agents/`, `SKILL.md` em disco do repo) | **N/A** | O Android opera sob sandbox sem acesso arbitrário a diretórios de repositórios locais; skills entram apenas por `BuiltInSkills` ou importação explícita via `OpenDocument` (`SkillCatalog.kt`). |
| Lista de comandos lida do projeto local (`listRead = true` com `knownTriggers` do repo) | **N/A** | `PayloadBuilder.kt:335-345` chama `buildEnhanceInput(EnhanceParams(...))` sem leitura de comandos de pasta local. |
| Leitura direta de `AGENTS.md` / `CLAUDE.md` / arquivos de regra em subpastas do workspace | **N/A** | Não há varredura automática de workspace no Android; regras vêm da biblioteca local (`LibraryRepository` / `Rule`) e anexos manuais. |

---

## Teste unitário executado

- **Comando:**
  ```powershell
  Set-Location C:\Users\notefael\projetos\prompt-lens\android; .\gradlew.bat :core:test
  ```
- **Resultado:** `Command exited with code 0` — `BUILD SUCCESSFUL in 24s` (`6 actionable tasks: 6 up-to-date`, Gradle 9.3.1).
- **Testes de `:app` (`testDebugUnitTest`) e emulador:** **NOT_RUN** nesta fatia C0 documental (nenhuma mudança de código foi feita).
