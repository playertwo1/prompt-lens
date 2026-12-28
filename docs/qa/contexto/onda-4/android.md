# Evidência Android — Onda 4 (S25, S27, S29, S30)

- **Branch**: `feat/contexto-s19-s32`
- **Data**: 2026-12-28
- **Ambiente**: Windows · Gradle (`.\gradlew.bat`, `ANDROID_HOME=C:\Users\notefael\AppData\Local\Android\Sdk`) · testes unitários JVM e verificação estática (sem aparelho/emulador)
- **Separação de prova**: os resultados `PASS` abaixo são exclusivamente de testes automatizados sintéticos em JVM e verificação estática. Execução em emulador/aparelho, leitor de tela real (TalkBack) e aceite humano seguem `NOT_RUN`.

## Alterações em `android/`

- `android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/QuickContext.kt`: adicionados os 5 atalhos da Onda 4 (`ctx-revisar-arquitetura`, `ctx-pre-mortem`, `ctx-jornada-usuario`, `ctx-prontidao`, `ctx-reversao`) com títulos e textos PT e EN idênticos a `docs/qa/contexto/atalhos.json`, na pasta `context-quality`, sem `pinSlot` e sem `trigger` (total = 23 atalhos de contexto e qualidade; 27 prompts no starter pack).
- `android/core/src/test/kotlin/io/github/playertwo1/promptlens/core/QuickContextTest.kt`: atualizado para validar todos os 23 atalhos das Ondas 1 a 4 (`S19`, `S20`, `S21`, `S22`, `S24`, `S25`, `S26`, `S27`, `S28`, `S29`, `S30`, `S32`) contra `docs/qa/contexto/atalhos.json`, idempotência de `mergeStarterPack` (27 prompts) e expansão de `{{workspace}}`, `{{branch}}` e `{{clipboard}}`.
- `android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/ContextArch.kt` (S25 / CPS25): avaliação técnica somente leitura sem iniciar refatoração (`reviewArchitectureProposal`), identificando componente reutilizável e migração evitável quando compatível, explicando o limite do reuso quando há requisito incompatível, além de rastrear contratos/chamadores, comparação atual vs proposta, riscos e incertezas.
- `android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/ContextPreMortem.kt` (S27 / CPS27): pré-mortem sem executar o plano e sem probabilidades inventadas (`runPreMortem`), cobrindo perda de conexão (sinal, teste, prevenção e recuperação) quando há dependência de rede e removendo esse risco quando a dependência sai, encaminhando defeitos já observados para S14, além da comparação de hipóteses com observação discriminante (`compareHypotheses`).
- `android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/ContextJourneyQa.kt` (S29 / CPS29): roteiro padrão (`defaultCoreJourneySteps`) e matriz de jornadas sem criar navegador ou executor (`evaluateJourneyMatrix`), cobrindo selecionar -> projeto -> refinar -> responder -> devolver + interrupção/vazio/cancelar, mantendo Windows em `NOT_RUN` quando há prova só no Android, marcando saída duplicada como `FAIL` e recusando aprovação por compilação ou roteiro gerado.
- `android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/ContextReadiness.kt` (S30 / CPS30): avaliação de prontidão (`assessDeliveryReadiness`) na ordem estrita `BLOCKED`, `INSUFFICIENT_EVIDENCE`, `READY_WITH_CAVEATS`, `READY`, plano de reversão (`buildRollbackPlan`) sinalizando `known = false` quando o ponto de restauração está ausente e zero ação externa executada.
- `android/core/src/test/kotlin/io/github/playertwo1/promptlens/core/ContextOnda4Test.kt`: 6 testes unitários cobrindo CPS25, CPS27, CPS29 e CPS30.

## Comandos executados e contagens reais

```powershell
$env:ANDROID_HOME = "C:\Users\notefael\AppData\Local\Android\Sdk"
Set-Location C:\Users\notefael\projetos\prompt-lens\android
.\gradlew.bat :core:test :app:testDebugUnitTest --tests "*library*" spotlessCheck detekt --console=plain --continue
```

- **Saída geral**: `1` em `36s` (`BUILD FAILED in 36s`) — falha isolada em `FixtureRunnerTest` aguardando sincronização da fixture compartilhada `docs/qa/android/fixtures/quick.json` pelo coordenador (fora do escopo de edição Android).
- **`:core:test` (XML)**: `56` testes executados, `55` aprovados, `1` falha, `0` ignorados:
  - `ContextOnda4Test`: `6` testes, `0` falhas (`cps25IdentificaComponenteReutilizavelEMigracaoEvitavelSemRefatorar`, `cps25ExplicaLimiteDoReusoQuandoRequisitoIncompativel`, `cps27CobrePerdaDeConexaoERemoveRiscoSemDependenciaESemProbabilidadeInventada`, `cps27ComparaHipotesesComObservacaoDiscriminante`, `cps29ProvaSoAndroidDeixaWindowsNotRunESaidaDuplicadaFalha`, `cps30ClassificaEmOrdemEstritaComPlanoDeReversaoEZeroAcaoExterna`).
  - `QuickContextTest`: `3` testes, `0` falhas (`starterPackIncluiVinteETresAtalhosDasOndas1A4IguaisAoAtalhosJson`, `restaurarDuasVezesNaoDuplicaEPreservaEdicaoEFavoritoESlots`, `variaveisExpandemNosAtalhosDeContextoEQualidade`).
  - `FixtureRunnerTest`: `1` teste, `1` falha (`todosOsCasosDasFixturesPassamOuSaoListadosComoNaoPortados`) — exclusivamente nos 3 subcasos de `docs/qa/android/fixtures/quick.json` que comparam o starter pack completo (`quick/quick/pacote_inicial_pt`, `quick/quick/pacote_inicial_en`, `quick/quick/mesclar_pacote_en`), pois a fixture compartilhada ainda contém apenas os 18 atalhos das Ondas 1 a 3 (22 prompts) em vez dos 23 atalhos (27 prompts).
  - Demais suites `:core:test` (`AgentHintsTest`=2, `ClarifyTest`=1, `ContextOnda3Test`=4, `FidelityTest`=3, `QuickRevisionTest`=4, `RedactionPerformanceTest`=3, `ScopeTest`=6, `SwarmAdvisorTest`=5, `SwarmCommandPromptTest`=5, `SwarmContractFixtureTest`=1, `SwarmTemplatesTest`=12): `46` testes, `0` falhas.
- **`:app:testDebugUnitTest --tests "*library*"` (XML)**: `20` testes executados, `20` aprovados, `0` falhas, `0` ignorados (`LibraryStoreTest`=13, `LibraryEditorLogicTest`=7).
- **`spotlessCheck`**: `PASS` (`0` violações).
- **`detekt`** (`:core:detekt`, `:app:detekt`, `:codex:detekt`): `PASS` (`0` violações).

## Pendências (`NOT_RUN`)

- **Emulador / aparelho Android**: `NOT_RUN`.
- **Leitor de tela real (TalkBack)**: `NOT_RUN`.
- **Aceite humano**: `NOT_RUN`.


## Reexecução após sincronização de `quick.json`

Após incluir os 5 atalhos da Onda 4 em `docs/qa/android/fixtures/quick.json` (27 prompts no starter pack):

```powershell
.\gradlew.bat :core:test --console=plain
```

- **Saída**: `0` em `19s` (`BUILD SUCCESSFUL in 19s`) — **56/56 testes aprovados** em `:core:test` (incluindo `FixtureRunnerTest`, `QuickContextTest` e `ContextOnda4Test`).
