# Evidência Android — Onda 1 (S26 e Pacote Contexto e qualidade)

- **Branch**: `feat/contexto-s19-s32`
- **Data**: 2026-12-28
- **Ambiente**: Windows · Gradle via `pesado.py` (JVM unit tests e compilação `androidTest`; sem aparelho/emulador)
- **Separação de prova**: os resultados `PASS` abaixo são exclusivamente de testes automatizados sintéticos em JVM e verificação estática/compilação. Execução em aparelho ou emulador, leitor de tela real (TalkBack) e aceite humano seguem `NOT_RUN`.

## Comandos executados e contagens reais

### 1. `:core:test`, `:app:testDebugUnitTest --tests "*editor*"`, `:app:compileDebugAndroidTestKotlin`, `spotlessCheck`, `detekt`

```powershell
python "<scratch>\pesado.py" <repo>\android <repo>\android\gradlew.bat :core:test :app:testDebugUnitTest --tests "*library*" :app:testDebugUnitTest --tests "*editor*" :app:compileDebugAndroidTestKotlin spotlessCheck detekt --console=plain
```

- **Saída**: `0` em `18s` (`BUILD SUCCESSFUL in 17s`)
- **Observação de filtro**: como `--tests "*editor*"` foi passado após `--tests "*library*"` para `:app:testDebugUnitTest`, esta rodada executou apenas `*editor*` em `:app`; `*library*` foi executado separadamente no comando 2 abaixo.
- **`:core:test` (XML)**: `46` testes, `0` falhas, `0` ignorados:
  - `ScopeTest`: `6` testes, `0` falhas (fixture `docs/qa/contexto/fixtures/escopo.json`, reaplicação, `stripScope`, EN, CRLF, `"sem"` dentro de palavra, comando `/slash`).
  - `QuickContextTest`: `3` testes, `0` falhas (igualdade exata contra `docs/qa/contexto/atalhos.json` para S24/S26/S28, idempotência de `mergeStarterPack`, preservação de item editado/slot, expansão de variáveis).
  - `FixtureRunnerTest`: `1` teste, `0` falhas (`303` casos nas 6 fixtures: `niveis` 18 pass / 8 não portado; `prompts` 115 pass; `quick` 33 pass; `regras` 42 pass; `segredos` 62 pass; `variaveis` 22 pass / 3 não portado; `0` falhas).
  - Demais suites `:core:test` (`AgentHintsTest`=2, `ClarifyTest`=1, `FidelityTest`=3, `QuickRevisionTest`=4, `RedactionPerformanceTest`=3, `SwarmAdvisorTest`=5, `SwarmCommandPromptTest`=5, `SwarmContractFixtureTest`=1, `SwarmTemplatesTest`=12): `36` testes, `0` falhas.
- **`:app:testDebugUnitTest --tests "*editor*"` (XML)**: `72` testes, `0` falhas, `0` ignorados (`AttachmentReaderTest`=18, `EditorSessionTest`=37, `PayloadBuilderTest`=9, `InstructionOriginsTest`=1, `EditorPresentationTest`=5, `FidelityPanelTest`=2).
- **`:app:compileDebugAndroidTestKotlin`**: `PASS` (inclui `ScopeFlowTest.kt`).
- **`spotlessCheck` e `detekt`**: `PASS` (`0` violações).

### 2. `:app:testDebugUnitTest --tests "*library*"`

```powershell
python "<scratch>\pesado.py" <repo>\android <repo>\android\gradlew.bat :app:testDebugUnitTest --tests "*library*" --console=plain
```

- **Saída**: `0` em `12s` (`BUILD SUCCESSFUL in 9s`)
- **Contagem real (XML)**: `19` testes, `0` falhas, `0` ignorados (`LibraryStoreTest`=12, `LibraryEditorLogicTest`=7).

## Casos de CPS26 no Android

| Caso CPS26 | Cobertura no núcleo (`ScopeTest`) | Cobertura na sessão (`EditorSessionTest`) | UI (`ScopeFlowTest`) | Estado |
|---|---|---|---|---|
| Quatro modos preservam o limite | `casosDaFixtureEscopoBatemNosQuatroModos` (`cps26-cor`, `ordem-limite-sugestao` em `escopo.json`) | `scopeApplyAndUndoRestoresExactOriginalWithZeroCalls`, `scopeReapplyAndRestoreOriginalKeepExactTextWithZeroCalls` | Compilado em `ScopeFlowTest`  | `PASS` (JVM sintético) / aparelho: ver "Emulador" |
| Nenhum modo impõe redesenho | `casosDaFixtureEscopoBatemNosQuatroModos`, `blocoEmInglesEContinuacaoCurtaEn` (frases do contrato sem redesenho nem alteração do original) | `scopeApplyAndUndoRestoresExactOriginalWithZeroCalls` | Compilado em `ScopeFlowTest` | `PASS` (JVM sintético) / aparelho: ver "Emulador" |
| Cancelar devolve o original exato | `reaplicarTrocaOBlocoEStripDevolveOriginalExato`, `crlfPreservadoByteAByteNoApplyEStrip` | `scopeRestoreWhenUnappliedLeavesOriginalExactWithZeroCalls`, `scopeReapplyAndRestoreOriginalKeepExactTextWithZeroCalls` | Compilado (`scope_cancel` e `scope_original` em `ScopeFlowTest`) | `PASS` (JVM sintético) / aparelho: ver "Emulador" |
| `"continue"` fica igual | `casosDaFixtureEscopoBatemNosQuatroModos` (`cps26-continue`, `continuacao-ok`), `blocoEmInglesEContinuacaoCurtaEn` | `scopeContinueDoesNotModifyDraftOrCreateUndoWithZeroCalls` | — | `PASS` (JVM sintético) |
| Aplicar e desfazer | `reaplicarTrocaOBlocoEStripDevolveOriginalExato` | `scopeApplyAndUndoRestoresExactOriginalWithZeroCalls` | Compilado (`scope_apply` + `action_undo` em `ScopeFlowTest`) | `PASS` (JVM sintético) / aparelho: ver "Emulador" |
| Zero chamadas de modelo | Funções puras em `Scope.kt` sem I/O ou rede | `assertTrue(improver.calls.isEmpty())` em todos os 4 testes S26 | Compilado (`improverCalls == 0` em `ScopeFlowTest`) | `PASS` (JVM sintético) / aparelho: ver "Emulador" |

## Emulador (28/12/2026)

`emulator-5554`, API 36, instalação por atualização (`adb install -r`).

- `am instrument -e class …ScopeFlowTest`: `OK (2 tests)`, repetido depois da correção dos nomes cortados.
- App aberto pelo painel de dispositivo: texto digitado, Escopo aberto, modo Equilibrado aplicado; o rascunho ficou com o original, o bloco e o limite, e "Desfazer" apareceu.
- A captura mostrou nomes de modo cortados. `LensSegmented` ganhou a opção `wrap` e o painel usa duas linhas.

## Pendências (`NOT_RUN`) e fora do escopo

- TalkBack e aceite humano: `NOT_RUN`.
- Fonte a 200%, tela estreita, inglês na tela e movimento reduzido: fora do escopo por decisão do dono.
- Falha conhecida `SwarmRoutineVariantTest.writeFileAtomicallyParaleloNaoCorrompeJsonENaoDeixaResiduoTmp`: anterior a esta onda, não alterada.
