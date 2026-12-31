# Fase C4 — Android/Kotlin (C4.1 a C4.6 + CPC4)

- **Branch**: `feat/composicao-c0-c5`
- **Worker**: `c4-android`
- **Escopo**: `android/app/src/main/java/io/github/playertwo1/promptlens/swarm/`, `android/app/src/main/java/io/github/playertwo1/promptlens/editor/PayloadBuilder.kt`, `android/app/src/test/java/io/github/playertwo1/promptlens/swarm/`, `android/app/src/test/java/io/github/playertwo1/promptlens/editor/`, `docs/qa/composicao/C4/android-c4.md`

## Resumo das mudanças

### C4.1 & C4.2 — Contratos por papel com vínculo opcional de `SkillRef` + validação de handoff
- Criado [SwarmRoleContracts.kt](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/swarm/SwarmRoleContracts.kt):
  - Reutiliza `io.github.playertwo1.promptlens.skills.SkillRef` (`id`, `version`, `digest`) sem duplicar o tipo.
  - Modelo `RoleContract` estende conceitualmente `WorkerSlice` com: `roleId`, `title`, `skillRef` opcional, `mode` (`RoleContractMode`), `producer`, `consumer`, `requiredFields`, `inputs`, `outputs`, `acceptanceProof`, `stopCondition`, `writePaths` e `dependsOn`.
  - Conversão bidirecional `toWorkerSlice()` / `fromLegacySlice()` e `RoleContractCodec` mantêm leitura retrocompatível de rascunhos JSON antigos sem os novos campos.
  - Regra explícita: `INTERNAL_ROLE_NAMES = setOf("esclarecer", "planejar", "revisar")`; `resolveCatalogSkillRefForInternalName` sempre retorna `null` e o validador emite aviso quando esses nomes internos não possuem vínculo explícito de `SkillRef`.
  - `RoleContractValidator.validate` detecta:
    - Falta de entrada obrigatória (`MissingRequiredInput`)
    - Inversão de ordem produtor→consumidor (`OrderInversion`)
    - Ciclos entre papéis via DFS (`Cycle`)
    - Conflito de escrita entre papéis por caminho normalizado ou glob/prefixo (`WriteConflict`)
    - Skill ausente, versão divergente ou digest divergente frente ao catálogo atual (`SkillNotFound`, `SkillVersionMismatch`, `SkillDigestMismatch`)
    - Destino sem suporte a delegação (`TargetDelegationUnavailable`) explicando o impedimento e permitindo fluxo individual somente quando `allowSingleAgentFallback = true`.
  - `RoleContractRenderer.render` declara explicitamente:
    - `NO_ENFORCEMENT_DISCLAIMER`: *"Esta prévia é apenas texto; o PromptLens não fiscaliza nem garante a execução no destino externo."* (`enforcesExternalTarget == false`)
    - `NO_ASSUMED_SUCCESS_RULE`: *"Nenhuma etapa dependente pode presumir sucesso da etapa anterior sem receber os campos obrigatórios e a prova de aceite."*
    - `startsAgents == false` (entrega apenas texto, nunca chama `SwarmEngine`).

### C4.3 — Cenários obrigatórios (`esclarecer → planejar → revisar`)
Cobertos em [SwarmRoleContractsTest.kt](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/test/java/io/github/playertwo1/promptlens/swarm/SwarmRoleContractsTest.kt) (11 testes):
- Fluxo válido preserva campos, método (`SkillRef`), produtor→consumidor, avisos de nomes internos e disclaimers, sem `[BLOQUEIO]`.
- Retirar entrada obrigatória `escopo` de `planejar` → `MissingRequiredInput`.
- Inverter `revisar` e `planejar` → `OrderInversion`; fechar dependência circular → `Cycle`.
- Trocar versão ou digest de `SkillRef` → `SkillVersionMismatch` / `SkillDigestMismatch`.
- Conflito de escrita (`src/auth/**` vs `src/auth/login.kt`) → `WriteConflict`.
- Destino sem delegação → explica impedimento; `canFallbackToSingleAgent` é `false` por padrão e `true` somente quando explicitamente permitido.

### C4.4 — Integração ao Melhorar (`SwarmPromptEnhancer.kt` & `PayloadBuilder.kt`)
- Em [SwarmPromptEnhancer.kt](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/swarm/SwarmPromptEnhancer.kt):
  - Parâmetro opcional `roleContracts: List<RoleContract> = emptyList()` em `build`, `resolveSystemDirective` e `enhance`.
  - Quando vazio (tarefas simples ou chamadas existentes), nenhum bloco longo de contrato é adicionado.
  - Quando preenchido, injeta bloco compacto preservando 1 comando inicial, 1 prompt final, 1 seção `## Pontos em aberto` quando há conflitos, sem verificações repetidas, com as regras de não presumir sucesso e não fiscalizar destino externo.
- Em [PayloadBuilder.kt](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/editor/PayloadBuilder.kt):
  - Parâmetro opcional `roleContracts: () -> List<RoleContract> = { emptyList() }` preservando comportamento atual quando omitido.
  - Validado em `PayloadBuilderTest.roleContractsOnlyAppearWhenProvidedAndKeepSingleCommandAndConflictRule`.

### C4.5 & C4.6 — Renderização por destino, reabertura, cancelamento e S23
- Renderização verificada para `Antigravity` (suportado, comando `/teamwork`), `CodexSubagents` (suportado), `ClaudeSubagents` (suportado) e `ClaudeAgentTeams` (experimental), além de estado `Unknown`, texto de indisponibilidade e distinção de custo entre renderização local (0 chamadas agora) e geração dinâmica (1 chamada para compor + custo estimado das etapas).
- Reabertura (round-trip completo JSON via `RoleContractCodec` + leitura de `WorkerSlice` legado) e propagação de `CancellationException` no `SwarmPromptEnhancer` validadas.
- Restrição de variante por projeto de S23 preservada (`routineVariantProjectId` usa exclusivamente `projectId`, nunca `projectName`).
- Nenhuma execução de agentes pelo criador (`SwarmEngine` nunca é invocado).

## Separação de provas (CPC4)

### Prova local — PASS
Comando executado em `C:\Users\notefael\projetos\prompt-lens\android` com `ANDROID_HOME=C:\Users\notefael\AppData\Local\Android\Sdk`:
```powershell
.\gradlew.bat :app:testDebugUnitTest --tests "*Swarm*" --tests "*PayloadBuilder*" --no-daemon
```
Resultado: **BUILD SUCCESSFUL in 1m 2s** — **184/184 testes PASS (0 falhas, 0 erros, 0 ignorados)**.

| Suíte | Testes | Falhas | Erros | Ignorados |
|---|---:|---:|---:|---:|
| `PayloadBuilderTest` | 20 | 0 | 0 | 0 |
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
- **Motivo**: fora do escopo local do worker `c4-android`; validação realizada exclusivamente via testes unitários JVM em `:app:testDebugUnitTest`, sem execução real em Antigravity, Codex, Claude Subagents ou Claude Agent Teams.

### Aceite humano — NOT_RUN
- **Motivo**: aguardando revisão humana da prévia, dos textos de indisponibilidade/avisos e fechamento do gate CPC4 pelo coordenador/usuário.
