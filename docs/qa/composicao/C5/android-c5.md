# Fase C5 — Android/Kotlin (C5.1 a C5.6 + CPC5)

- **Branch**: `feat/composicao-c0-c5`
- **Worker**: `c5-android`
- **Escopo**: `android/app/src/main/java/io/github/playertwo1/promptlens/swarm/SwarmCollaboration.kt`, `android/app/src/test/java/io/github/playertwo1/promptlens/swarm/SwarmCollaborationTest.kt`, `docs/qa/composicao/C5/android-c5.md`
- **Intocados (conforme ownership)**: `crates/`, `android/core/`, `docs/roadmap/` (nenhum `git commit`/`git push`).

## Resumo das mudanças

### C5.1 — Conselheiro estendido (`SwarmCollaborationAdvisor`)
- Criado [SwarmCollaboration.kt](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/swarm/SwarmCollaboration.kt) delegando diretamente para `io.github.playertwo1.promptlens.core.recommendMode` (API existente preservada sem tocar `android/core/`).
- Acrescenta ao conselheiro:
  - Dependência entre entregas (`hasDeliveryDependency`)
  - Necessidade de conversa direta entre pares (`needsDirectPeerChat`)
  - Custo/orçamento (`BudgetTier`: `Tight`, `Standard`, `Flexible`)
  - Suporte do destino (`target` / `targetCapability` + `supportsSharedTaskList`), mantendo a estratégia independente da capacidade do destino (`strategyIndependentOfTarget = true`)
  - Escolha manual preservada (`manualOverride`) com avisos apenas informativos
  - Empate (`tie = true`) e restrição de orçamento/suporte favorecem a opção mais simples (`WorkMode.SingleAgent`)

### C5.2 — Piloto 1: Acordo de interface (`InterfaceAgreementPilot`)
- Perfil opt-in para `SwarmMode.Parallel` ou `SwarmMode.Teamwork`.
- Estrutura fixa do piloto: 1 líder (`Integrator`), 2 pares distintos (`Worker`/`Executor`) e 1 verificador identificado (`Verifier`), validados por `validatePlan(plan)`.
- Exige exemplo de entrada/saída **válido e inválido** congelado (`frozen = true`) antes de dividir a implementação, com assinatura SHA-256 determinística (`digest()`).
- Usa lista compartilhada (`shared_task_list`) **apenas** quando `supportsSharedTaskList && targetCapability.supportsDelegation`; caso contrário centraliza a transferência no coordenador (`coordinator_centralized`).
- `detectIncompatibleContractChange` detecta: remoção de campo obrigatório (`FieldRemoved`), esvaziamento de exemplo (`SampleCleared`), alteração sem avanço de versão (`VersionRegressedOrUnchanged`) e mutação silenciosa dos exemplos (`SilentSampleMutation`).

### C5.3 — Piloto 2: Reconciliação sobre versão fixa (`VersionReconciliationPilot`)
- Separa explicitamente autor e verificador(es) (auto-revisão é rejeitada).
- Exige critério explícito, evidência não vazia e vínculo com o mesmo `artifactId` + `artifactVersion` fixo em cada objeção.
- Reabre **apenas** conclusões afetadas por objeções válidas `Confirmed` ou `Inconclusive`; demais conclusões permanecem em `preservedConclusionIds`.
- Ausência de retorno de qualquer verificador gera `MissingVerifierReturn` com status `EvaluationStatus.NotRun` e resultado geral `ReconciliationStatus.NotRun` — **nunca** tratado como aprovação.
- Preserva o escopo de R12 (`r12GenericReviewScopeExpanded = false`): não expande o estilo genérico Revisão (revertido após 3 a 11 com 4 empates).

### C5.4, C5.5 & C5.6 — Comparação local, matriz de destinos e decisão CPC5
- `CollaborationEvaluator.compare` compara `single_agent`, `simple_delegation`, `interface_agreement` e `version_reconciliation` sobre o mesmo `requestId` e `planVersion` (rejeita divergência de versão/pedido).
- Métricas estruturais locais são registradas (`taskCount`, `estimatedCalls`, `repeatedContextUnits`, `coverageCount`, `criticalFailures`, `conflictsDetected`, `attempts`), enquanto `blindTextEvaluation`, `destinationExecution`, `durationStatus` e `costStatus` ficam explicitamente como `NOT_RUN` na ausência de execução real observada.
- `CollaborationEvaluator.versionedTargetMatrix()` expõe snapshot somente-leitura dos 4 destinos (`Antigravity`, `CodexSubagents`, `ClaudeSubagents`, `ClaudeAgentTeams`) derivado de `defaultTargetCapability`, sem editar configurações externas (`sharedTaskListConfirmed = false`, `externalExecution = NOT_RUN`).

## Decisão por perfil (CPC5 — Android)

| Perfil | Decisão CPC5 | Motivo | Alternativa preservada |
|---|---|---|---|
| `single_agent` | **Preservado (referência)** | Opção mais simples; vence em empate, orçamento apertado ou ausência de prova no destino. | — |
| `simple_delegation` | **Piloto opt-in / `NOT_RUN` para promoção** | Sem execução real observada no destino. | `single_agent` |
| `interface_agreement` | **Piloto opt-in / `NOT_RUN` para promoção** | Prova local estrutural concluída; sem execução real observada nos destinos nem aceite humano. | `single_agent` |
| `version_reconciliation` | **Piloto opt-in / `NOT_RUN` para promoção** | Prova local estrutural concluída preservando R12; sem execução real observada nos destinos nem aceite humano. | `single_agent` |

> **Regra CPC5 aplicada**: sem execução real observada no destino, nenhum perfil multiagente é promovido permanentemente. Empate ou ausência de prova favorece a opção mais simples (`single_agent`).

## Matriz de destinos versionada (C5.5 — somente leitura)

| Destino | Suporte declarado | Delegação | Lista compartilhada confirmada | Fonte | Execução externa |
|---|---|---|---|---|---|
| `antigravity` | `suportado` | Sim | Não | `SwarmRoleContracts.kt:defaultTargetCapability` | `NOT_RUN` |
| `codex_subagents` | `suportado` | Sim | Não | `SwarmRoleContracts.kt:defaultTargetCapability` | `NOT_RUN` |
| `claude_subagents` | `suportado` | Sim | Não | `SwarmRoleContracts.kt:defaultTargetCapability` | `NOT_RUN` |
| `claude_agent_teams` | `experimental` | Sim | Não | `SwarmRoleContracts.kt:defaultTargetCapability` | `NOT_RUN` |

## Separação de provas (CPC5)

### Prova local — PASS
Comando executado em `C:\Users\notefael\projetos\prompt-lens\android` com `ANDROID_HOME=C:\Users\notefael\AppData\Local\Android\Sdk`:
```powershell
.\gradlew.bat :app:testDebugUnitTest --tests "*Swarm*" --no-daemon
```
Resultado: **BUILD SUCCESSFUL in 1m** — **179/179 testes PASS (0 falhas, 0 erros, 0 ignorados)**.

| Suíte | Testes | Falhas | Erros | Ignorados |
|---|---:|---:|---:|---:|
| `SwarmCollaborationTest` | 15 | 0 | 0 | 0 |
| `SwarmDrawingTest` | 4 | 0 | 0 | 0 |
| `SwarmDynamicStateTest` | 3 | 0 | 0 | 0 |
| `SwarmEngineTest` | 17 | 0 | 0 | 0 |
| `SwarmFixturesAndCodecTest` | 7 | 0 | 0 | 0 |
| `SwarmFlowTest` | 7 | 0 | 0 | 0 |
| `SwarmHostDraftTest` | 3 | 0 | 0 | 0 |
| `SwarmHostTest` | 4 | 0 | 0 | 0 |
| `SwarmMotorTest` | 27 | 0 | 0 | 0 |
| `SwarmPlanLogicTest` | 9 | 0 | 0 | 0 |
| `SwarmPromptDraftStoreTest` | 6 | 0 | 0 | 0 |
| `SwarmPromptEnhancerTest` | 13 | 0 | 0 | 0 |
| `SwarmRefineLogicTest` | 8 | 0 | 0 | 0 |
| `SwarmRoleContractsTest` | 11 | 0 | 0 | 0 |
| `SwarmRoutineTest` | 7 | 0 | 0 | 0 |
| `SwarmRoutineVariantTest` | 20 | 0 | 0 | 0 |
| `SwarmRunViewTest` | 13 | 0 | 0 | 0 |
| `SwarmStreamingTest` | 5 | 0 | 0 | 0 |

### Execução no destino — NOT_RUN
- **Motivo**: fora do escopo local do worker `c5-android`; nenhuma execução real foi observada em Antigravity, Codex Subagents, Claude Subagents ou Claude Agent Teams. Duração e custo real permanecem indisponíveis (`NOT_RUN`).

### Aceite humano — NOT_RUN
- **Motivo**: aguardando avaliação humana/cega do texto e decisão final do gate CPC5 pelo coordenador/usuário.
