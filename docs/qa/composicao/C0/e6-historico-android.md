# C0 — Auditoria E6 e preparo de R5 no Android (C0.4)

- **Branch:** `feat/composicao-c0-c5`
- **Revisão base:** `9b4bc034`
- **Referência documental:** [`docs/roadmap/evolucao-v1/E6-ENXAME.md`](file:///C:/Users/notefael/projetos/prompt-lens/docs/roadmap/evolucao-v1/E6-ENXAME.md)
- **Escopo:** Confronto somente leitura entre a documentação da E6 (alinhada ao R11 em 25/12/2026) e o código Android real. Nenhuma sessão real foi retomada e nenhum código-fonte foi alterado.

---

## Separação de provas

| Categoria | Estado | Motivo |
|---|---|---|
| **Prova local** | **PASS** (inspeção estática de código em `9b4bc034`) | Leitura direta de `E6-ENXAME.md`, `SwarmRoutes.kt`, `SwarmRunScreens.kt`, `SwarmRunParts.kt`, `SwarmEngine.kt`, `SwarmHub.kt`, `PayloadBuilder.kt`, `ResultContent.kt` e `FidelityPanel.kt`. |
| **Execução no destino** | **NOT_RUN** | Proibido retomar sessões reais nesta etapa; auditoria apenas estática. |
| **Aceite humano** | **PASS (decisão Opção C implementada)** | Decisão do dono registrada e aplicada em `refactor/android-e6-static-history`: histórico congelado/migrado para formato puramente estático somente leitura e `SwarmEngine` aposentado e removido. |

---

## Arquivos reais localizados no módulo `android/`

| Nome buscado | Caminho real |
|---|---|
| `SwarmRoutes` | [`android/app/src/main/java/io/github/playertwo1/promptlens/ui/swarm/SwarmRoutes.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/ui/swarm/SwarmRoutes.kt) |
| `SwarmRunScreens` | [`android/app/src/main/java/io/github/playertwo1/promptlens/ui/swarm/SwarmRunScreens.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/ui/swarm/SwarmRunScreens.kt) |
| `SwarmRunParts` (apoio) | [`android/app/src/main/java/io/github/playertwo1/promptlens/ui/swarm/SwarmRunParts.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/ui/swarm/SwarmRunParts.kt) |
| `SwarmEngine` | [`android/app/src/main/java/io/github/playertwo1/promptlens/swarm/SwarmEngine.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/swarm/SwarmEngine.kt) |
| `SwarmHub` (orquestrador) | [`android/app/src/main/java/io/github/playertwo1/promptlens/swarm/SwarmHub.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/swarm/SwarmHub.kt) |
| `ResultContent` | [`android/app/src/main/java/io/github/playertwo1/promptlens/ui/editor/ResultContent.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/ui/editor/ResultContent.kt) |
| `FidelityPanel` (apoio R5) | [`android/app/src/main/java/io/github/playertwo1/promptlens/ui/editor/FidelityPanel.kt`](file:///C:/Users/notefael/projetos/prompt-lens/android/app/src/main/java/io/github/playertwo1/promptlens/ui/editor/FidelityPanel.kt) |

---

## Verificação do preparo da correção de R5 em `ResultContent`

Em [`docs/roadmap/REFINAMENTO-PROMPTS.md:66-69`](file:///C:/Users/notefael/projetos/prompt-lens/docs/roadmap/REFINAMENTO-PROMPTS.md#L66), R5 exige conferir localmente desvios ("faltou" / "foi acrescentado") com opção de preparar correção **sem reenviar sozinho**.

| Etapa do preparo de R5 | Arquivo:linha | Estado observado em `9b4bc034` |
|---|---|---|
| Origem legítima no `system` (`systemContext`) | `PayloadBuilder.kt:80-81, 262-264` | **OK.** `PreparedPayload.systemContext` reúne `resolvedRules.activeTexts + structure?.sections.orEmpty() + directives` com comentário explícito `(R5)`. |
| Montagem de `FidelityInputs` | `EditorSession.kt:711-715` | **OK.** Inclui `activeCommand`, `user` e `systemContext` (mascarados, somente em memória). |
| Painel de desvios no resultado | `ResultContent.kt:199-206`; `FidelityPanel.kt:55-116` | **OK.** `FidelityPanel` recebe `result`, exibe contagem de `missing`/`added` e o botão **"Preparar correção"**. |
| Integração com refinamento sem auto-envio | `ResultContent.kt:202-213`; `FidelityPanel.kt:24-35` | **OK.** `onPrepareCorrection` apenas preenche `refinement` via `mergeCorrectionIntoRefinement` e foca `refineFocus` no `RefinementComposer`. Nenhum envio automático ocorre até o usuário acionar `session.refine(refinement)`. |
| Reavaliação local ao editar | `EditorSession.kt:308-341` | **OK.** `editResult` reavalia `checkFidelity` com debounce de `250 ms`. |
| Teste opcional "Leitor novo" (R13) | `ResultContent.kt:257-266` | **OK.** Exibido apenas em `TAB_RESULT`, acionado manualmente (`onRun = session::runFreshReader`). |

---

## Confronto `E6-ENXAME.md` vs código real (`9b4bc034`)

`E6-ENXAME.md:3-5` afirma:

> *"As telas `SwarmRunContent` e `SwarmArtifactContent` permanecem apenas para abrir execuções antigas já salvas no aparelho; as antigas telas de criação de execução (`SwarmPlanScreens.kt`) foram removidas."*

### Divergência constatada

| Afirmação em `E6-ENXAME.md` | Realidade no código (`9b4bc034`) |
|---|---|
| `SwarmPlanScreens.kt` foi removida e novas criações usam apenas o criador de prompts (`SwarmPromptScreens.kt`). | **Confere.** Nenhuma chamada de produção a `swarm.start()` ou `hub.start()` foi encontrada em `android/app/src/main`. As rotas `ENXAME_MODO` e `ENXAME_PLANO` em `SwarmRoutes.kt:48-164` abrem `SwarmTemplateSelectorContent` e `SwarmPromptBuilderContent`. |
| `SwarmRunContent` e `SwarmArtifactContent` permanecem **"apenas para leitura / somente leitura"** de execuções antigas. | **NÃO confere totalmente.** `SwarmArtifactContent` é essencialmente leitura + uso do texto, mas **`SwarmRunContent` continua conectado a métodos ativos de execução/retomada do `SwarmEngine` via `SwarmHub`** (`SwarmRoutes.kt:171-189`). |

---

## Classificação detalhada do fluxo E6 no Android

### (a) Puramente histórico / leitura (e reuso de texto)

- **`SwarmArtifactContent`** (`SwarmRunScreens.kt:171-263`): lê metadados do artefato (autor, modelo, conta, versão), parecer/objeções, diff entre versões e entradas. Só oferece `UseButtons` (inserir no editor, salvar na biblioteca, ou continuar em conversa via `SendToAgentConfirm` se não for privada).
- **`SwarmRunRow`** (`SwarmRunScreens.kt:94-105`): exibe resumo somente leitura na lista de execuções antigas.
- **Visualização em `SwarmRunContent`** (`SwarmRunScreens.kt:108-155`): `Chips`, `ParallelBody`, `BoostBody`, `TeamworkBody`, `RevisedBody`, leitura de `FinalResult` e `SwarmRunActions.onDelete` (exclusão local com confirmação em `AlertDialog`, `SwarmRunScreens.kt:507-527`).
- **Exclusão de execuções antigas**: `hub.delete(id)` (`SwarmRoutes.kt:187`, `SwarmHub.kt:496-502`) remove apenas o registro local.
- **Envio de texto já pronto para conversa**: `onContinue` (`SwarmRoutes.kt:252-279`) abre `SendToAgentConfirm` — não retoma o enxame antigo, apenas cria uma conversa nova mediante confirmação explícita.

### (b) Ainda pode disparar execução real ou retomada

Mesmo sem UI de criação de novas execuções (`SwarmPlanScreens.kt` removida), **o motor completo continua compilado, ligado e acionável** em execuções antigas salvas:

| Ação de UI | Rota / Wiring | Motor real acionado | Condição para aparecer |
|---|---|---|---|
| **Retomar (`swarm_resume`)** | `SwarmRunScreens.kt:493-499` → `SwarmRoutes.kt:182` | `hub.resume(id)` → `SwarmEngine.resume()` (`SwarmEngine.kt:133-160`) → `launchOrchestrator` | `canResume(run)` (`status == Interrupted \|\| Cancelled`, `SwarmRunParts.kt:96`) e mesmo projeto (`!otherProject`). |
| **Repetir ramo (`swarm_retry_<id>`)** | `SwarmRunScreens.kt:389-397` → `SwarmRoutes.kt:184` | `hub.retry(id, taskId)` → `SwarmEngine.retry()` (`SwarmEngine.kt:187-234`) → `launchOrchestrator` | `canRetry(run, taskId)` (`Failed`, `Uncertain` ou `stoppedByLimit`, `SwarmRunParts.kt:113-117`) e `!otherProject`. |
| **Responder pergunta do árbitro (`swarm_answer`)** | `SwarmRunParts.kt:774-783` → `SwarmRoutes.kt:185` | `hub.answer(id, text)` → `SwarmEngine.answer()` (`SwarmEngine.kt:250-272`) → `launchOrchestrator` | `runState(run) == RunState.NeedsInput` e `!otherProject`. |
| **Adicionar rodada / devolver ao executor** | `SwarmRunScreens.kt:158-164` → `SwarmRoutes.kt:186` | `hub.addRound(id)` → `SwarmEngine.addRound()` (`SwarmEngine.kt:278-299`) → `launchOrchestrator` | `canAddRound(run)` e `!otherProject`. |
| **Pausar (`swarm_pause`) / Cancelar (`swarm_cancel`)** | `SwarmRunScreens.kt:485-506` → `SwarmRoutes.kt:181, 183` | `hub.pause(id)` / `hub.cancel(id)` → `SwarmEngine.pause()` / `cancel()` (`SwarmEngine.kt:113-130, 163-181`) | `status == Running` (ou `paused` para Cancelar). |
| **Motor legado completo (`SwarmEngine`)** | `SwarmEngine.kt:1-1926` | `start()`, `runRoutine()`, `runParallel()`, `runBoost()`, `runTeamwork()`, `runDebate()` | Mantido em `android/app`, embora `SwarmHub.start()` não tenha mais chamador de UI em `main`. |

### (c) Decisão tomada e implementada — **Opção C** (30/12/2026)

O dono do produto escolheu a **Opção C**, implementada na branch `refactor/android-e6-static-history`:

1. **Migração/congelamento idempotente (`SwarmRun.kt`, `SwarmModels.kt`, `SwarmRunStore.kt`):** ao carregar execuções legadas do disco, `freezeAsStaticHistory()` marca `archived = true`, desativa `paused`, converte status ativos (`Running`, `Pending`) para `Interrupted`, converte `outcome = NeedsInput` para `Interrupted` e marca chamadas `Running` como `Uncertain`, preservando integralmente artefatos, versões/diffs (`inputRefs`), pareceres, objeções, `finalSummary`, `pendingQuestion`, `minorityArguments` e `ownerAnswers`. Arquivos legados são regravados uma única vez no disco de forma idempotente.
2. **UI 100% somente leitura + reuso de texto + exclusão (`SwarmRoutes.kt`, `SwarmRunScreens.kt`, `SwarmRunParts.kt`, `SwarmHost.kt`):** removidos todos os controles e callbacks de execução ativa (`onPause`, `onResume`, `onCancel`, `onRetry`, `onAnswer`, `onAddRound`, `swarm_pause`, `swarm_resume`, `swarm_cancel`, `swarm_retry_*`, `swarm_answer`). Preservados visualização completa em `SwarmRunContent` e `SwarmArtifactContent`, copiar/inserir no editor, salvar na biblioteca, enviar texto pronto para nova conversa com confirmação (`SendToAgentConfirm`) e excluir registro local com confirmação (`AlertDialog`).
3. **Aposentadoria de `SwarmEngine` (`SwarmEngine.kt` removido, `SwarmHub.kt`, `AppGraph.kt`):** `SwarmEngine.kt` foi excluído do projeto (`0` referências em `android/app/src/main`). `SwarmHub` atua exclusivamente como fachada de histórico estático, rascunhos do criador de prompts e variantes locais de rotina (S17/S18), sem nenhuma capacidade de iniciar ou retomar agentes.
4. **Cobertura de testes (`SwarmStaticHistoryTest.kt` + suíte Android):** os testes unitários do motor legado foram substituídos por `SwarmStaticHistoryTest.kt`, validando migração idempotente de JSON legado, preservação de dados, retenção/revogação de fontes/exclusão local e garantia estrutural de ausência de métodos de execução em `SwarmHub` e `SwarmRunActions`.
