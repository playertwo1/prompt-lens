# Evidência Android — Onda 2 (S32 — Laboratório de prompts)

- **Branch**: `feat/contexto-s19-s32`
- **Data**: 2026-12-28
- **Ambiente**: Windows · Gradle (`.\gradlew.bat`, `ANDROID_HOME=C:\Users\notefael\AppData\Local\Android\Sdk`) · testes unitários JVM e verificação estática (sem aparelho/emulador)
- **Separação de prova**: os resultados `PASS` abaixo são exclusivamente de testes automatizados sintéticos em JVM e verificação estática. Execução em emulador/aparelho, leitor de tela real (TalkBack) e aceite humano seguem `NOT_RUN`.

## Alterações em `android/`

- `android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/QuickContext.kt`: incluído o atalho `ctx-comparar-prompts` (fatia `S32`, títulos e textos PT e EN idênticos a `docs/qa/contexto/atalhos.json`) na pasta `context-quality`, sem `pinSlot` e sem `trigger`.
- `android/core/src/test/kotlin/io/github/playertwo1/promptlens/core/QuickContextTest.kt`: atualizado para validar os 8 atalhos de contexto e qualidade (7 da Onda 1 + `ctx-comparar-prompts` da Onda 2, totalizando 12 prompts no starter pack) contra `docs/qa/contexto/atalhos.json`, incluindo idempotência de `mergeStarterPack` e expansão de variáveis em `ctx-comparar-prompts`.

## Comandos executados e contagens reais

```powershell
$env:ANDROID_HOME = "$env:LOCALAPPDATA\Android\Sdk"
Set-Location C:\Users\notefael\projetos\prompt-lens\android
.\gradlew.bat :core:test :app:testDebugUnitTest --tests "*library*" spotlessCheck detekt --console=plain
```

- **Saída geral**: `1` em `32s` (`BUILD FAILED in 31s`) — falha isolada em `FixtureRunnerTest` aguardando sincronização da fixture compartilhada `docs/qa/android/fixtures/quick.json` (fora do escopo de edição Android).
- **`:core:test` (XML)**: `46` testes executados, `45` aprovados, `1` falha, `0` ignorados:
  - `QuickContextTest`: `3` testes, `0` falhas (`starterPackIncluiOitoAtalhosDasOndas1E2IguaisAoAtalhosJson`, `restaurarDuasVezesNaoDuplicaEPreservaEdicaoEFavoritoESlots`, `variaveisExpandemNosAtalhosDeContextoEQualidade`).
  - `FixtureRunnerTest`: `1` teste, `1` falha (`todosOsCasosDasFixturesPassamOuSaoListadosComoNaoPortados`) — exclusivamente nos 3 subcasos de `docs/qa/android/fixtures/quick.json` que comparam o starter pack completo (`quick/quick/pacote_inicial_pt`, `quick/quick/pacote_inicial_en`, `quick/quick/mesclar_pacote_en`), pois a fixture compartilhada gerada pelo lado Rust ainda contém apenas os 7 atalhos da Onda 1 (sem `ctx-comparar-prompts`).
  - Demais suites `:core:test` (`AgentHintsTest`=2, `ClarifyTest`=1, `FidelityTest`=3, `QuickRevisionTest`=4, `RedactionPerformanceTest`=3, `ScopeTest`=6, `SwarmAdvisorTest`=5, `SwarmCommandPromptTest`=5, `SwarmContractFixtureTest`=1, `SwarmTemplatesTest`=12): `42` testes, `0` falhas.
- **`:app:testDebugUnitTest --tests "*library*"` (XML)**: `20` testes executados, `20` aprovados, `0` falhas, `0` ignorados (`LibraryStoreTest`=13, `LibraryEditorLogicTest`=7).
- **`spotlessCheck`**: `PASS` (`0` violações).
- **`detekt`** (`:core:detekt`, `:app:detekt`, `:codex:detekt`): `PASS` (`0` violações).

## Reexecução após sincronização de `quick.json`

Após incluir `ctx-comparar-prompts` em `docs/qa/android/fixtures/quick.json`:

```powershell
.\gradlew.bat :core:test --console=plain
```

- **Saída**: `0` em `17s` (`BUILD SUCCESSFUL in 17s`) — **46/46 testes aprovados** em `:core:test` (incluindo `FixtureRunnerTest` e `QuickContextTest`).

## Pendências (`NOT_RUN`)

- **Emulador / aparelho Android**: `NOT_RUN`.
- **Leitor de tela real (TalkBack)**: `NOT_RUN`.
- **Aceite humano**: `NOT_RUN`.
