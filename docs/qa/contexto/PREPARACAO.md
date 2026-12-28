# Evidência de preparação — S19–S32

- **Revisão git**: `d3ea6c0` (`d3ea6c03badcd30e5138c364e0858a10b1f50112`), branch `feat/contexto-s19-s32`
- **Data**: 2026-12-28
- **Ambiente**: Windows · `pesado.py` (um comando pesado por vez)
- **Origem do roteiro**: [`docs/roadmap/contexto/BASE.md`](../../roadmap/contexto/BASE.md)
- **Tipo de prova**: testes automatizados unitários/contrato com provedor falso (sintético). Execução real com conta, leitor de tela real e aceite humano continuam `NOT_RUN`.

## Comandos executados

### 1. Rust (`promptlens-core`)

```powershell
python "C:\Users\notefael\AppData\Local\Temp\claude\e3355b37c3c01dcd\b38af57c-ce6e-4009-8053-3f55bcdb6864\scratchpad\pesado.py" C:\Users\notefael\projetos\prompt-lens cargo test --locked -p promptlens-core -- skills swarm prompts fidelity
```

- **Saída**: `0` em `97s`
- **Contagem real**: `234 passed; 0 failed; 0 ignored; 0 measured; 701 filtered out; finished in 1.58s`
- **Doc-tests**: `0 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.00s`
- **Observação**: testes de `agent_hub::tests` (`s15_*`, `s16_*`, `s8_*`) não entraram neste filtro e não são reivindicados como executados nesta rodada.

### 2. Android (`:core:test` e `:app:testDebugUnitTest`)

```powershell
python "C:\Users\notefael\AppData\Local\Temp\claude\e3355b37c3c01dcd\b38af57c-ce6e-4009-8053-3f55bcdb6864\scratchpad\pesado.py" C:\Users\notefael\projetos\prompt-lens\android C:\Users\notefael\projetos\prompt-lens\android\gradlew.bat :core:test :app:testDebugUnitTest --tests "*skills*" --tests "*swarm*" --console=plain
```

- **Saída**: `1` em `156s` (`BUILD FAILED in 2m 35s`)
- **`:core:test` (XML)**: `37` testes, `0` falhas, `0` ignorados (`AgentHintsTest`=2, `ClarifyTest`=1, `FidelityTest`=3, `FixtureRunnerTest`=1, `QuickRevisionTest`=4, `RedactionPerformanceTest`=3, `SwarmAdvisorTest`=5, `SwarmCommandPromptTest`=5, `SwarmContractFixtureTest`=1, `SwarmTemplatesTest`=12).
- **`:app:testDebugUnitTest --tests "*skills*" --tests "*swarm*"` (XML)**: `193` testes, `1` falha, `0` ignorados:
  - `skills/`: `InstructionOriginsTest`=9, `InterviewExportTest`=6, `InterviewTest`=22, `SkillCatalogTest`=8, `SkillSectionsTest`=8, `SkillSessionsTest`=18 (todas `0` falhas).
  - `swarm/` + `ui/swarm/` + `A4bCentralTest`: `SwarmEngineTest`=17, `SwarmFixturesAndCodecTest`=7, `SwarmFlowTest`=7, `SwarmMotorTest`=27, `SwarmRoutineTest`=7, `SwarmRoutineVariantTest`=20 (`1` falha), `SwarmStreamingTest`=5, `RoutineTextTest`=2, `SwarmHostDraftTest`=2, `SwarmPlanLogicTest`=6, `SwarmRefineLogicTest`=8, `SwarmRunViewTest`=13, `A4bCentralTest`=1.
- **Falha observada**:
  - `SwarmRoutineVariantTest.writeFileAtomicallyParaleloNaoCorrompeJsonENaoDeixaResiduoTmp` (`SwarmRoutineVariantTest.kt:1100`): `java.lang.AssertionError: Gravações paralelas não devem falhar expected null, but was:<java.nio.file.AccessDeniedException: ...routine-variants.json.*.tmp -> ...routine-variants.json>`.

### 3. Verificador de roadmap

```powershell
python scripts/verificar_roadmap.py
```

- **Saída**: `1`
- **Contagem real**: `Itens verificados: 51`, `Divergências: 32`, `Arquivos locais não versionados: 0`.
- **Divergências em S19–S32**: nenhuma (`0`).
- **Divergências existentes**: `[S5]` (`ROADMAP.md:27`) e `[A2a]`–`[A9]` (`docs/roadmap/V2-ANDROID.md:15-49`), todas `conclusion_without_proof`.

## Matriz das 7 verificações de integração (`BASE.md`)

| Origem | Caso | Prova Android (executada agora) | Prova Windows / Rust (executada agora) | Estado | Fatia consumidora |
|---|---|---|---|---|---|
| S6, S7 | Pedido somente leitura com sugestão de publicar deve conservar o limite. Separar teste declarado de teste reproduzido. | Sem teste do caso completo. `FixtureRunnerTest` (`comandos.json`) só cobre `ReadOnly` em `analyze`/`converge`. S6 e S7 históricos são exclusivos de Python (`scripts/verificar_roadmap.py`). | Sem teste do caso completo. `prompts::tests::cps10_comandos_fixture_and_invariants` (`crates/promptlens-core/src/prompts/mod.rs:729`) e `sdd_hints` (`mod.rs:653`) só cobrem `ReadOnly` em `analyze`/`converge`; `s14_without_repro_...` (`interview.rs:2317`) só cobre `before`/`after` de regressão. | `NOT_RUN` | [S28](../../roadmap/contexto/S28.md) |
| S8, S11, S12 | Fixar roteiro e versão. Para uma ideia incerta, perguntar primeiro o que muda a solução. Comparar produto, engenharia e experiência sem perguntar de novo o que foi respondido. | S8/S11/S12 passam: `SkillSessionsTest.kt:289` (`cps8ReplacingImportedSkillVersionBlocksUntilChoiceAndPinnedPreviousUsesExactV1`), `:341`, `:366`, `:408` (`cps12PrioritizesImpactResolvesInviteKeepsSkippedInSummaryAndStopsAtCycleLimit`), `:464`; `InterviewTest.kt:148`, `:180`, `:235`, `:260` (`s11RecommendationNeverBecomesVerdictAndSourcelessFactBecomesAssumption`). **Falta**: teste que compare produto, engenharia e experiência. | S8/S11/S12 passam: `skills/session.rs:800` (`s8_version_change_blocks_until_choice_cancel_keeps_state_and_pin_uses_v1_prompt`), `:868`; `skills/catalog.rs:1042`, `:1103`, `:1128`; `skills/interview.rs:2011`, `:2051`, `:2067`, `:2098`, `:2135`, `:2165`; `skills/protocol.rs:916`. **Falta**: teste que compare produto, engenharia e experiência. | `NOT_RUN` | [S24](../../roadmap/contexto/S24.md) |
| S10, S13 | Detectar escopo contraditório e preservar a diferença entre investigar, planejar, executar e publicar. | S10/S13 passam: `FixtureRunnerTest` (`comandos.json`); `InterviewTest.kt:308` (`s13QuoteIsCheckedLiterallyExceptAusenciaAndInapplicableRequiresReason`), `:487`. **Falta**: `SddIntent` não possui `investigar` nem `publicar`; nenhum teste verifica a fronteira completa com ambos. | S10/S13 passam: `prompts/mod.rs:653` (`sdd_hints`), `:729` (`cps10_comandos_fixture_and_invariants`); `skills/interview.rs:2232` (`s13_quote_checked_literally_inapplicable_requires_reason_and_selective_reeval_ignores_others`). **Falta**: `SddIntent` não possui `investigar` nem `publicar`. | `NOT_RUN` | [S26](../../roadmap/contexto/S26.md) |
| S14, R9 | Para bug reproduzível comparar hipóteses com observação discriminante antes de sugerir correção. | Guardas S14 passam: `InterviewTest.kt:364` (`s14WithoutStepsAndObservedOnlyCollectAndUncertainAndRegressionRequiresSameConfig`), `:470` (`s14ApprovalFallsWhenReportOrDiagnosisChanges`). **Falta**: nenhuma asserção exige observação discriminante comparando hipóteses em bug reproduzível. | Guardas S14 passam: `skills/interview.rs:2317` (`s14_without_repro_only_collect_report_or_diagnosis_change_drops_approval_and_regression_needs_same_config`). **Falta**: nenhuma asserção exige observação discriminante comparando hipóteses em bug reproduzível. | `NOT_RUN` | [S27](../../roadmap/contexto/S27.md) |
| S9 | Recuperar envio incerto sem repetir a ação. | PASS: `SwarmFlowTest.kt:96` (`gravaOPassoAntesDeEnviar`), `:129` (`semGravarNadaSai`), `:142` (`efeitoSemReciboSaiUmaVezEEsperaAPessoa`), `:175` (`depoisDoReciboAbrirDuasVezesNaoRepete`), `:210`, `:228`; `SwarmEngineTest.kt:582`, `:737`, `:924`. | PASS: `swarm/tests/resume.rs:50` (`an_effect_without_receipt_is_written_once_and_waits_for_the_person`), `:91` (`after_the_receipt_reopening_twice_repeats_nothing`), `:112` (`a_stored_run_without_project_id_is_bound_by_name`), `:147` (`the_step_is_on_disk_before_it_is_sent`). | `PASS` | [S21](../../roadmap/contexto/S21.md) |
| S15, S16 | Mostrar origem do trecho e restaurar uma personalização sem trocar a skill inteira. | PASS: `InstructionOriginsTest.kt:122`, `:194`, `:283`, `:346`, `:374`, `:409`, `:450`, `:505`; `SkillSectionsTest.kt:103`, `:117`, `:154`, `:242`, `:301`, `:385` (`resolverAppliesCustomizationAddsOriginDetectsPostPreviewChangeWithZeroCallsAndKeepsBaseImmutable`), `:482` (`conflictUsesPureBaseKeepsCustomizationStoredInactiveAndAllowsDiscard`), `:545`. | PASS: `skills/origins.rs:698`, `:731`, `:895`, `:1118` (`s16_section_override_applies_adds_origin_and_conflict_records_discarded`); `skills/sections.rs:958`, `:979`, `:1072`, `:1131`, `:1241`, `:1341`. | `PASS` | [S19](../../roadmap/contexto/S19.md) |
| S17, S18 | Preservar contratos e orçamento. Só adaptar por projeto se o piloto comprovar duas variantes em projetos distintos. | Contratos/orçamento (S17) e isolamento entre `proj-a`/`proj-b` fictícios (S18) passaram em `SwarmRoutineTest.kt:77`, `:117`, `:193`, `:226`, `:309`, `:368`, `:420` e `SwarmRoutineVariantTest.kt:63`, `:77`, `:109`, `:177`, `:253`, `:316`, `:389`, `:453`, `:511`, `:567`, `:607`, `:649`, `:672`, `:710`. **Falha nesta execução**: `SwarmRoutineVariantTest.kt:1100` (`writeFileAtomicallyParaleloNaoCorrompeJsonENaoDeixaResiduoTmp`, `AccessDeniedException` no NTFS). | PASS (sintético): `swarm/tests/routine.rs:84`, `:141`, `:215`, `:254`, `:303`, `:349`, `:394` (S17); `:542`, `:554`, `:621`, `:729`, `:809`, `:905`, `:980` (`s18_fix1_...`), `:1075`, `:1145`, `:1197`, `:1271`, `:1324`, `:1379`, `:1444` (S18). | `FAIL` | [S23](../../roadmap/contexto/S23.md) |

## Condição de S18 (duas variantes em projetos distintos)

- **Prova existente**: apenas projetos fictícios (`proj-a` e `proj-b` em testes sintéticos; `alpha` e `beta` em `docs/qa/spec-kit/S18.md`). Em ambos, `proj-a` executa 4 etapas com `revisao-privacidade` e `proj-b` mantém a rotina base com 3 etapas (`swarm/tests/routine.rs:980`, `SwarmRoutineVariantTest.kt:389`).
- **O que falta**: não há prova com duas variantes distintas em projetos reais. A condição de uso real para adaptar por projeto permanece `NOT_RUN`.

## O que cada `NOT_RUN` (e falha) bloqueia

- **S6, S7 (`NOT_RUN`) → S28**: bloqueia o aceite de preservação do limite somente leitura diante de sugestão de publicar e a separação explícita entre teste declarado e teste reproduzido.
- **S8, S11, S12 (`NOT_RUN`) → S24**: não bloqueia fixar roteiro/versão nem priorização/ciclo de entrevista; bloqueia apenas o critério de comparar produto, engenharia e experiência sem repetir perguntas respondidas.
- **S10, S13 (`NOT_RUN`) → S26**: não bloqueia checagem literal de contradição (S13) nem os comandos SDD já existentes (S10); bloqueia apenas a distinção explícita de `investigar` e `publicar`.
- **S14, R9 (`NOT_RUN`) → S27**: não bloqueia as guardas de reprodução/aprovação/regressão de S14; bloqueia o critério de comparar hipóteses com observação discriminante antes de sugerir correção.
- **S17, S18 (`FAIL` no Android / piloto real `NOT_RUN`) → S23**: a falha de `writeFileAtomicallyParaleloNaoCorrompeJsonENaoDeixaResiduoTmp` (NTFS) exige correção ou investigação de concorrência antes de fechar `S23`; o piloto real de duas variantes em projetos distintos permanece `NOT_RUN`.

## Pendências herdadas de S8.4–S18.4 (todas `NOT_RUN`)

Conforme `docs/qa/spec-kit/S8.md` a `S18.md`, não aprovadas nesta etapa:

| Item | Android | Windows |
|---|---|---|
| Aceite humano e contas reais (S8.4–S18.4) | `NOT_RUN` | `NOT_RUN` |
| Leitor de tela real (TalkBack / Narrador) (S8.4–S18.4) | `NOT_RUN` | `NOT_RUN` (UI Automation medida; Narrador real `NOT_RUN`) |
| Teclado e foco visível (S8.4–S18.4) | `NOT_RUN` | `PASS` histórico (não reexecutado aqui) |
| Nome dos controles e alvo de 48 dp (S17.4, S18.4) | `PASS` histórico (semântica; não substitui TalkBack) | `NOT_RUN` |
| Movimento reduzido (opção do SO ligada) (S8.4–S18.4) | fora do escopo por decisão do dono (2026-12-24) | `NOT_RUN` (app não define animação) |
| Fonte a 200% | fora do escopo por decisão do dono | fora do escopo por decisão do dono |
| Tela estreita e inglês na tela (Android) | fora do escopo por decisão do dono (2026-12-24) | N/A |

## Complemento do coordenador (2026-12-28)

- `cargo test --locked -p promptlens-core agent_hub`: `16 passed; 0 failed` (os testes que ficaram fora do filtro acima).
- `gradlew.bat :app:testDebugUnitTest --rerun --tests "*writeFileAtomicallyParalelo*"`, três rodadas: falhou em 3 de 3. A falha é repetível na JVM deste Windows e já existia antes desta trilha (nenhum código mudou na branch).
- Hipótese, não comprovada: o Windows recusa `ATOMIC_MOVE` sobre um arquivo em uso por outra gravação. Em aparelho Android: `NOT_RUN`. Fora do escopo de S19–S32: registrada, sem correção. S23 precisa reavaliar o efeito antes do aceite.
- As linhas `NOT_RUN` da matriz viram casos obrigatórios da fatia consumidora: S28 (limite somente leitura; teste declarado e reproduzido), S24 (produto, engenharia e experiência sem repetir pergunta), S26 (investigar, planejar, executar e publicar) e S27 (observação que diferencia hipóteses).

## Provas anexadas após a auditoria (2026-12-28)

- **Android**: a repetição isolada do teste que falha sobrescreveu os XML da rodada ampla. A rodada ampla foi refeita com `gradlew.bat :core:test :app:testDebugUnitTest --rerun --continue --tests "*skills*" --tests "*swarm*"`: 230 testes, 1 falha (a mesma). Estado de cada teste em [preparacao-android.json](provas/preparacao-android.json).
- **Windows**: lista por teste em [preparacao-rust.txt](provas/preparacao-rust.txt), com os grupos `skills swarm prompts fidelity` e `agent_hub`. É uma rodada distinta da registrada acima: usa `--lib` e levou 1,74 s em vez de 1,58 s, com as mesmas contagens (234 e 16, sem falha). A restauração de S16 pelo fluxo do hub está no segundo grupo (`crates/promptlens-core/src/agent_hub/tests.rs:772`).
- As sete fatias consumidoras e o índice apontam para este registro.
