# Evidência Android — Onda 3 (S19, S20, S21, S22)

- **Branch**: `feat/contexto-s19-s32`
- **Data**: 2026-12-28
- **Ambiente**: Windows · Gradle (`.\gradlew.bat`, `ANDROID_HOME=C:\Users\notefael\AppData\Local\Android\Sdk`) · testes unitários JVM e verificação estática (sem aparelho/emulador)
- **Separação de prova**: os resultados `PASS` abaixo são exclusivamente de testes automatizados sintéticos em JVM e verificação estática. Execução em emulador/aparelho, leitor de tela real (TalkBack) e aceite humano seguem `NOT_RUN`.

## Alterações em `android/`

- `android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/QuickContext.kt`: adicionados os 10 atalhos da Onda 3 (`ctx-mapear-projeto`, `ctx-explicar-arquitetura`, `ctx-descobrir-existente`, `ctx-fonte-verdade`, `ctx-impacto`, `ctx-reduzir-contexto`, `ctx-organizar-contexto`, `ctx-continuar-sessao`, `ctx-preparar-sessao`, `ctx-auditar-docs`) com títulos e textos PT e EN idênticos a `docs/qa/contexto/atalhos.json`, na pasta `context-quality`, sem `pinSlot` e sem `trigger` (total = 18 atalhos de contexto e qualidade; 22 prompts no starter pack).
- `android/core/src/test/kotlin/io/github/playertwo1/promptlens/core/QuickContextTest.kt`: atualizado para validar todos os 18 atalhos das Ondas 1 a 3 (`S19`, `S20`, `S21`, `S22`, `S24`, `S26`, `S28`, `S32`) contra `docs/qa/contexto/atalhos.json`, idempotência de `mergeStarterPack` (22 prompts) e expansão de `{{workspace}}`, `{{branch}}` e `{{clipboard}}`.
- `android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/ContextMap.kt` (S19 / CPS19): mapa lógico editável (`ContextMap`, `selectContextForTask`) com seleção por tarefa e dependências, explicação de inclusões/exclusões, sinalização de conflitos, comparação de tamanho e lacunas de acesso sem expor conteúdo em cache quando permissão é retirada.
- `android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/ContextValidity.kt` (S20 / CPS20): escopos (`GLOBAL`, `PROJECT`, `FEATURE`, `RUN`, `TEMPORARY`), isolamento estrito entre projetos A e B, expiração de temporários, desativar/remover recalculando prévia sem promover ordem de sessão a regra permanente.
- `android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/ContextHandoff.kt` (S21 / CPS21): pacote mínimo portátil (`HandoffPackage`), redação de segredos via `redactSecretsDetailed` antes de exportar (`exportHandoffPackage`), reconferência de revisão/caminhos/provas invalidando apenas conclusões divergentes (`resumeFromHandoff`) e bloqueio de despacho duplicado/incerto (`checkDispatchAllowed`).
- `android/core/src/main/kotlin/io/github/playertwo1/promptlens/core/ContextAudit.kt` (S22 / CPS22): auditoria somente leitura (`auditDocumentation`) detectando referência quebrada, versão divergente, duplicata e decisão superada, preservando documentos históricos identificados e distinguindo falta de acesso (`ACCESS_DENIED`) de arquivo removido (`REMOVED`).
- `android/core/src/test/kotlin/io/github/playertwo1/promptlens/core/ContextOnda3Test.kt`: 4 testes unitários cobrindo CPS19, CPS20, CPS21 e CPS22.

## Comandos executados e contagens reais

```powershell
$env:ANDROID_HOME = "C:\Users\notefael\AppData\Local\Android\Sdk"
Set-Location C:\Users\notefael\projetos\prompt-lens\android
.\gradlew.bat :core:test :app:testDebugUnitTest --tests "*library*" spotlessCheck detekt --console=plain --continue
```

- **Saída geral**: `1` em `49s` (`BUILD FAILED in 49s`) — falha isolada em `FixtureRunnerTest` aguardando sincronização da fixture compartilhada `docs/qa/android/fixtures/quick.json` pelo coordenador (fora do escopo de edição Android).
- **`:core:test` (XML)**: `50` testes executados, `49` aprovados, `1` falha, `0` ignorados:
  - `ContextOnda3Test`: `4` testes, `0` falhas (`cps19SelecionaLoginETesteExcluiPagamentoESinalizaLacunaSemExporCache`, `cps20IsolaProjetosAExpiraTemporarioDesativaDecisaoESemPromoverSessao`, `cps21RedigeSegredosReconferindoRevisaoEProvasEBloqueiaDespachoDuplicado`, `cps22DetectaQuebradaVersaoDuplicataPreservaHistoricoEDistingueFaltaDeAcesso`).
  - `QuickContextTest`: `3` testes, `0` falhas (`starterPackIncluiDezoitoAtalhosDasOndas1A3IguaisAoAtalhosJson`, `restaurarDuasVezesNaoDuplicaEPreservaEdicaoEFavoritoESlots`, `variaveisExpandemNosAtalhosDeContextoEQualidade`).
  - `FixtureRunnerTest`: `1` teste, `1` falha (`todosOsCasosDasFixturesPassamOuSaoListadosComoNaoPortados`) — exclusivamente nos 3 subcasos de `docs/qa/android/fixtures/quick.json` que comparam o starter pack completo (`quick/quick/pacote_inicial_pt`, `quick/quick/pacote_inicial_en`, `quick/quick/mesclar_pacote_en`), pois a fixture compartilhada ainda contém apenas os 8 atalhos das Ondas 1 e 2 (12 prompts) em vez dos 18 atalhos (22 prompts).
  - Demais suites `:core:test` (`AgentHintsTest`=2, `ClarifyTest`=1, `FidelityTest`=3, `QuickRevisionTest`=4, `RedactionPerformanceTest`=3, `ScopeTest`=6, `SwarmAdvisorTest`=5, `SwarmCommandPromptTest`=5, `SwarmContractFixtureTest`=1, `SwarmTemplatesTest`=12): `42` testes, `0` falhas.
- **`:app:testDebugUnitTest --tests "*library*"` (XML)**: `20` testes executados, `20` aprovados, `0` falhas, `0` ignorados (`LibraryStoreTest`=13, `LibraryEditorLogicTest`=7).
- **`spotlessCheck`**: `PASS` (`0` violações).
- **`detekt`** (`:core:detekt`, `:app:detekt`, `:codex:detekt`): `PASS` (`0` violações).

## Pendências (`NOT_RUN`)

- **Emulador / aparelho Android**: `NOT_RUN`.
- **Leitor de tela real (TalkBack)**: `NOT_RUN`.
- **Aceite humano**: `NOT_RUN`.


## Reexecução após sincronização de `quick.json`

Após incluir os 10 atalhos da Onda 3 em `docs/qa/android/fixtures/quick.json` (22 prompts no starter pack):

```powershell
.\gradlew.bat :core:test --console=plain
```

- **Saída**: `0` em `22s` (`BUILD SUCCESSFUL in 22s`) — **50/50 testes aprovados** em `:core:test` (incluindo `FixtureRunnerTest`, `QuickContextTest` e `ContextOnda3Test`).
