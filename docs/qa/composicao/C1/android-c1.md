# C1 — Seleção verificável de skills (Android/Kotlin)

- **Branch:** `feat/c1-selecao`
- **Worktree:** `C:\Users\notefael\.t3\scratch\wt-promptlens-c1`
- **Plataforma:** Android / Kotlin (`android/app`)
- **Escopo:** C1.1 a C1.4 + CPC1 no gerador dedicado de Skills (`SkillPromptEnhancer.kt` e `SkillCatalogScreens.kt`). `PayloadBuilder.kt` mantido sem exigir cabeçalho.

---

## Separação de provas

| Categoria | Estado | Evidência / Motivo |
|---|---|---|
| **Prova local** | **PASS** | `.\gradlew.bat :app:testDebugUnitTest --tests "*SkillPromptEnhancerTest*" --tests "*SkillDynamicStateTest*"` com `ANDROID_HOME=C:\Users\notefael\AppData\Local\Android\Sdk` → `BUILD SUCCESSFUL in 10m 1s` (`30 actionable tasks: 24 executed, 6 from cache`). `SkillPromptEnhancerTest`: `13/13` passou; `SkillDynamicStateTest`: `4/4` passou. |
| **Execução no destino** | **NOT_RUN** | Emulador/dispositivo Android não iniciado nesta fatia. |
| **Aceite humano** | **NOT_RUN** | Aguarda revisão visual/funcional na tela Biblioteca → Gerar em aparelho ou emulador. |

---

## Mudanças realizadas

| Arquivo | O que mudou |
|---|---|
| [`SkillPromptEnhancer.kt`](file:///C:/Users/notefael/.t3/scratch/wt-promptlens-c1/android/app/src/main/java/io/github/playertwo1/promptlens/skills/SkillPromptEnhancer.kt) | Adicionado `SkillProvenance` (`SuggestedFromSummary`, `InstructionsIncluded`, `ConfirmedInvocation`). `SkillDynamicPrompt` passou a capturar `eligibleSkillIds` e `includedFullInstructions`. `SkillEnhanceOutput` passou a expor `provenance` e `hasSelectionHeader` (distinguindo `SKILLS: nenhuma` de resposta legada sem cabeçalho). `parseResponse` preserva escolha resolvida em `Manual`/`Combined`, descarta IDs fora dela com aviso local sem apagar o Markdown, aceita lista vazia em `Auto` filtrada pelo conjunto enviado, deduplica na ordem original, não atribui skill em `Off` e nunca infere `ConfirmedInvocation` da resposta do modelo. |
| [`SkillCatalogScreens.kt`](file:///C:/Users/notefael/.t3/scratch/wt-promptlens-c1/android/app/src/main/java/io/github/playertwo1/promptlens/ui/skills/SkillCatalogScreens.kt) | `SkillGeneratedOutput` (e seu `Saver`) persiste e restaura `provenance` e `hasSelectionHeader`, mantendo compatibilidade retroativa com bundle legado de 3 campos. A seção de resultado renderiza os IDs aplicados sanitizados, o rótulo de proveniência e os avisos locais, diferenciando lista vazia com cabeçalho de resposta legada sem cabeçalho. |
| [`strings_skills_spec.xml`](file:///C:/Users/notefael/.t3/scratch/wt-promptlens-c1/android/app/src/main/res/values/strings_skills_spec.xml) e [`values-en/strings_skills_spec.xml`](file:///C:/Users/notefael/.t3/scratch/wt-promptlens-c1/android/app/src/main/res/values-en/strings_skills_spec.xml) | Strings PT-BR e EN para rótulo de skills aplicadas, proveniência (`Sugerida pelo resumo`, `Instruções incluídas`, `Invocação confirmada`), lista vazia e legado sem cabeçalho. |
| [`SkillPromptEnhancerTest.kt`](file:///C:/Users/notefael/.t3/scratch/wt-promptlens-c1/android/app/src/test/java/io/github/playertwo1/promptlens/skills/SkillPromptEnhancerTest.kt) | Cobertura de todos os critérios de CPC1 (manual divergente + fantasma + duplicado, combinado deduplicado, Auto vazio vs legado sem cabeçalho, Auto filtrando fora do conjunto, `Off`, legado em Manual sem inferir execução, captura de `eligibleSkillIds` e `includedFullInstructions`). |
| [`SkillDynamicStateTest.kt`](file:///C:/Users/notefael/.t3/scratch/wt-promptlens-c1/android/app/src/test/java/io/github/playertwo1/promptlens/ui/skills/SkillDynamicStateTest.kt) | Round-trip do `Saver` com `provenance` e `hasSelectionHeader`, além de restauração segura de estado legado com 3 campos. |

---

## Matriz CPC1 — Esperado vs Observado

| Caso | Esperado | Observado (teste local) |
|---|---|---|
| **Manual `planejar` + `SKILLS: revisar-prompt, fantasma, planejar, planejar`** | Apenas `planejar` aplicado, aviso local para descartados, Markdown preservado, proveniência `InstructionsIncluded`. | **PASS** — `manualSelectionDiscardsOutOfSelectionAndPhantomIdsAndWarnsWithoutErasingMarkdown`. |
| **Combined (`planejar`, `revisar-prompt`, `planejar`) + `SKILLS: revisar-prompt, planejar, revisar-prompt, inexistente`** | Preserva escolha resolvida deduplicada (`[planejar, revisar-prompt]`), aviso para `inexistente`, Markdown preservado. | **PASS** — `combinedSelectionPreservesResolvedOrderAndDeduplicates`. |
| **Auto com `SKILLS: nenhuma`** | 0 atribuições, `provenance = null`, `hasSelectionHeader = true`, Markdown preservado. | **PASS** — `autoEmptyListReturnsZeroAttributionsAndIsDistinctFromLegacyWithoutHeader`. |
| **Auto legado sem cabeçalho (`PROMPT:` ausente)** | 0 atribuições, `provenance = null`, `hasSelectionHeader = false`, texto preservado. | **PASS** — `autoEmptyListReturnsZeroAttributionsAndIsDistinctFromLegacyWithoutHeader`. |
| **Auto com IDs válidos + fantasma + duplicado** | Deduplica na ordem original (`[revisar-prompt, planejar]`), descarta `fantasma` com aviso local, `provenance = SuggestedFromSummary`. | **PASS** — `autoFiltersUnknownIdsAndDeduplicatesInOriginalOrder`. |
| **Modo `Off` e Manual legado sem cabeçalho** | `Off` sem atribuição; Manual legado preserva texto e escolha resolvida sem inferir `ConfirmedInvocation`. | **PASS** — `offModeAndLegacyManualPreserveContractWithoutInferringExecution`. |
| **Captura de conjunto elegível em `build(...)`** | Manual com `eligibleSkillIds = [planejar]` e `includedFullInstructions = true`; Auto com IDs do catálogo e `includedFullInstructions = false`. | **PASS** — `buildCapturesEligibleIdsAndFullInstructionsFlag`. |
| **Chamadas adicionais à IA** | Zero chamadas adicionais. | **PASS** — nenhuma chamada extra adicionada; tudo resolvido localmente em `build`/`parseResponse`. |
| **Editor comum (`PayloadBuilder.kt`)** | Mantém composição única sem exigir cabeçalho `SKILLS:`/`MOTIVO:`/`PROMPT:`. | **PASS** — `PayloadBuilder.kt` não foi alterado. |
| **Restauração da prévia (`Saver`)** | Preserva `appliedSkillIds`, `rationale`, `warnings`, `provenance`, `hasSelectionHeader` e restaura legado de 3 campos. | **PASS** — `SkillDynamicStateTest` (`4/4`). |
