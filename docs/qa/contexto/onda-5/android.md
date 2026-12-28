# Evidência Android — Onda 5 (S23, S31)

- **Branch**: `feat/contexto-s19-s32`
- **Revisão base**: `2c9dae4`
- **Data**: 2026-12-28
- **Ambiente**: Windows · Gradle (`.\gradlew.bat`, `ANDROID_HOME=C:\Users\notefael\AppData\Local\Android\Sdk`) · testes unitários JVM e verificação estática (sem aparelho/emulador)
- **Separação de prova**: os resultados `PASS` abaixo são exclusivamente de testes automatizados sintéticos em JVM e verificação estática. Variante por projeto em S23 (piloto S18), execução em emulador/aparelho, leitor de tela real (TalkBack) e aceite humano seguem `NOT_RUN`.

## Alterações em `android/`

- `android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/QuickContext.kt`: adicionados os 2 atalhos finais da Onda 5 (`ctx-rotina` para S23 e `ctx-retrospectiva` para S31) com títulos e textos PT e EN idênticos a `docs/qa/contexto/atalhos.json`, na pasta `context-quality`, sem `pinSlot` e sem `trigger` (total = **25 atalhos** em `context-quality`; **29 prompts** no starter pack).
- `android/core/src/test/kotlin/io/github/playertwo1/promptlens/core/QuickContextTest.kt`: atualizado para validar todos os 25 atalhos contra `docs/qa/contexto/atalhos.json`, idempotência de `mergeStarterPack` (29 prompts) e expansão de variáveis incluindo `ctx-rotina` e `ctx-retrospectiva`.
- `android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/ContextRoutine.kt` (S23 / CPS23): núcleo puro Kotlin de rotina editável com etapas, responsáveis, entradas, saídas, verificações e separação entre regras fixas e parâmetros por execução (`extractRoutineDraft`, `RoutineDraft`, `RoutineStep`, `RoutineParameter`); reordenação preservando campos e responsáveis (`reorderRoutineSteps`, `moveRoutineStep`); validação de dependências detectando ciclos, campos sem produtor e entradas fora de ordem (`validateRoutine`); geração de instruções textuais individuais ou para enxame sem disparar agentes (`renderRoutineInstructions`); sessão de edição onde cancelar não salva (`RoutineEditSession`); e serialização/reabertura pura em Kotlin preservando todos os campos e responsáveis (`serializeRoutine`, `deserializeRoutine`).
- `android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/ContextRetrospective.kt` (S31 / CPS31): núcleo puro Kotlin de retrospectiva rastreável (`buildRetrospective`) relacionando decisões revistas, retrabalho, custos e falhas a eventos documentados (`DocumentedRunEvent`), separando circunstâncias locais/temporárias (que não viram regra) de sugestões reutilizáveis com diff (`diffLines`) e caso de regressão para S32 (`S32RegressionCase`), exigindo decisão explícita antes de incorporar (`applyRetrospectiveDecision`) e conservando memória (`KnowledgeStore`) e prompts (`QuickPrompt`) originais idênticos em caso de pendência ou rejeição.
- `android/core/src/test/kotlin/io/github/playertwo1/promptlens/core/ContextOnda5Test.kt`: 5 testes unitários cobrindo CPS23 e CPS31.

## Comandos executados e contagens reais

```powershell
$env:ANDROID_HOME = "C:\Users\notefael\AppData\Local\Android\Sdk"
Set-Location C:\Users\notefael\projetos\prompt-lens\android
.\gradlew.bat :core:test :app:testDebugUnitTest --tests "*library*" spotlessCheck detekt --console=plain --continue
```

- **Saída geral**: `1` em `35s` (`BUILD FAILED in 35s`) — falha isolada em `FixtureRunnerTest` aguardando sincronização da fixture compartilhada `docs/qa/android/fixtures/quick.json` pelo coordenador (fora do escopo de edição Android).
- **`:core:test` (XML)**: `61` testes executados, `60` aprovados, `1` falha, `0` ignorados:
  - `ContextOnda5Test`: `5` testes, `0` falhas (`cps23ConverteMoveRevisaoAntesDoPlanoApontaEntradaAusenteEReabrePreservandoTudo`, `cps23DetectaCiclosECamposSemProdutor`, `cps23GeraInstrucoesIndividualEEnxameSemDispararAgentesECancelarNaoSalva`, `cps31SeparaInstrucaoAmbiguaDeIndisponibilidadeTemporariaERejeicaoConservaOriginais`, `cps31IgnoraEventoSemReferenciaDocumentadaParaSugestaoReutilizavel`).
  - `QuickContextTest`: `3` testes, `0` falhas (`starterPackIncluiTodosOsVinteECincoAtalhosIguaisAoAtalhosJson`, `restaurarDuasVezesNaoDuplicaEPreservaEdicaoEFavoritoESlots`, `variaveisExpandemNosAtalhosDeContextoEQualidade`).
  - `FixtureRunnerTest`: `1` teste, `1` falha (`todosOsCasosDasFixturesPassamOuSaoListadosComoNaoPortados`) — exclusivamente nos 3 subcasos de `docs/qa/android/fixtures/quick.json` que comparam o starter pack completo (`quick/quick/pacote_inicial_pt`, `quick/quick/pacote_inicial_en`, `quick/quick/mesclar_pacote_en`), pois a fixture compartilhada ainda contém apenas os 23 atalhos das Ondas 1 a 4 (27 prompts) em vez dos 25 atalhos (29 prompts).
  - Demais suites `:core:test` (`AgentHintsTest`=2, `ClarifyTest`=1, `ContextOnda3Test`=4, `ContextOnda4Test`=6, `FidelityTest`=3, `QuickRevisionTest`=4, `RedactionPerformanceTest`=3, `ScopeTest`=6, `SwarmAdvisorTest`=5, `SwarmCommandPromptTest`=5, `SwarmContractFixtureTest`=1, `SwarmTemplatesTest`=12): `52` testes, `0` falhas.
- **`:app:testDebugUnitTest --tests "*library*"` (XML)**: `20` testes executados, `20` aprovados, `0` falhas, `0` ignorados (`LibraryStoreTest`=13, `LibraryEditorLogicTest`=7).
- **`spotlessCheck`**: `PASS` (`0` violações).
- **`detekt`** (`:core:detekt`, `:app:detekt`, `:codex:detekt`): `PASS` (`0` violações).

## Pendências (`NOT_RUN`)

- **Variante por projeto em S23 (piloto S18 com duas variantes em projetos reais)**: `NOT_RUN` (bloqueia apenas o aceite de variante por projeto, conforme `S23.md`).
- **Emulador / aparelho Android**: `NOT_RUN`.
- **Leitor de tela real (TalkBack)**: `NOT_RUN`.
- **Aceite humano**: `NOT_RUN`.


## Reexecução após sincronização de `quick.json`

Após incluir os 2 atalhos finais da Onda 5 em `docs/qa/android/fixtures/quick.json` (29 prompts no starter pack; todos os 25 atalhos de `atalhos.json`):

```powershell
.\gradlew.bat :core:test --console=plain
```

- **Saída**: `0` em `19s` (`BUILD SUCCESSFUL in 19s`) — **61/61 testes aprovados** em `:core:test` (incluindo `FixtureRunnerTest`, `QuickContextTest` e `ContextOnda5Test`).
