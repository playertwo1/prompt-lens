# A4a — Autonomia por sessão: evidência de QA

**Tudo foi verificado com executor SIMULADO** (`SimulatedEffects` em `src/debug`, `SimulatedEffectExecutor` em `src/test`) no emulador `promptlens_api36` (`emulator-5554`) e na JVM. Esta versão não tem ferramentas nem projetos reais (projetos chegam em A8a). **Aparelho físico: NOT_RUN** (não foi tocado). Ferramentas reais: **NOT_RUN** (A9).

Base: HEAD `893702b` com a árvore de trabalho sem commit (nada foi commitado nesta tarefa).
APKs das rodadas instrumentadas (SHA-256, prefixo): debug `ab7f8610…`, androidTest `792a26fe…` (o APK de teste é o final, reconstruído depois da correção do `performScrollTo`).

## Resumo

| Item | Estado | Prova |
|---|---|---|
| A4a.1 modo por nome, explicação, só na sessão | PASS | `AutonomyComponents.kt:92` (chip), `:139` (painel); ligado em `AgentScreens.kt`, `OverlayAgentTab.kt:55`; `AutonomyConversationTest.panelExplainsTheThreeLevels…`, `…chipShowsTheModeName…`, `AutonomyOverlayTest.choosingTheModeInsideThePanel…` |
| A4a.2 padrão por conta + projeto, só sessões novas | PASS (com ressalva) | `AutonomyDefaults.kt:39`; `SessionStore.createSession` (`:167`); `AutonomyDefaultsTest` (6), `SessionAutonomyTest.projectDefaultAppliesOnlyToNewSessionsNeverToOpenOnes`, `AutonomyConversationTest.newSessionStartsFromTheProjectDefault…`. Ressalva: em produção não existe projeto, então a linha "Usar como padrão" aparece desativada com "O padrão exige um projeto"; o caminho ativo só foi exercitado com sessões criadas pelo teste com `projectId` |
| A4a.3 política central e checagem antes do efeito | PASS (política + barreira + conta) | `AutonomyPolicy.decide` `AutonomyPolicy.kt:167` (conta primeiro, `:176`; apresentação `:198`); `EffectBarrier.kt:193` (`submit`); `AutonomyMatrixTest` (360 casos) + `AutonomyPolicyRulesTest`. Nada da IA/arquivo chega a `setAutonomy` (`SessionAutonomyTest.nothingFromTheAiResponseChangesTheMode`). Ligação a ferramentas reais: NOT_RUN (não existem) |
| A4a.4 troca de modo reavalia a fila; cancelar; estado | PASS na barreira e no cartão; sem operação real | `EffectBarrier.setMode` `:242`, `cancel` `:255`; `EffectBarrierTest` (29 testes no total); cartão `OperationCard` `AutonomyComponents.kt:286`, `AutonomyCardsTest` (3 testes). A operação real não existe nesta versão: o cartão foi exercitado com estado simulado |
| A4a.5 aprovação vale uma vez; retomada sem repetir | PASS (barreira + cartão) | `EffectBarrier.approve` `:210`; `snapshot`/`restore` na barreira; `EffectBarrierTest.approvalIsOneShot…`, `restoreTurnsRunningIntoUncertain…`; `AutonomyConversationTest.approvalCard…ApprovesOnceWithTwoTaps`, `AutonomyOverlayTest.approvalCardInTheBubble…`. Gravação em disco do snapshot: **pendente, é da A4d** (só existe em memória) |
| A4a.6 matriz parametrizada e cenários | PASS | `AutonomyMatrixTest` (15 ações × 3 modos × solicitada × escopo × disponível = 360), `EffectBarrierTest` (29), `SessionAutonomyTest` (12), `SimulatedEffectsTest` (1), `AutonomyDefaultsTest` (6) |
| CPA4a | PASS (simulado) | `EffectBarrierTest.cpa4aAdvancedThenSupervisedBeforePushThenRejectAndBackToAdvancedSendsNothing`: Avançado com edição em execução e teste/push/PR na fila → Supervisionado pausa os três → recusar push e PR, voltar a Avançado → 0 envios (contados por id no executor). SHA de ferramenta real: NOT_RUN (A9) |
| Aparelho físico | NOT_RUN | — |

## Verificação

| Comando | Resultado |
|---|---|
| `:app:testDebugUnitTest` | 610 testes, 0 falhas, 0 ignorados (antes: 594) |
| `:core:test` / `:codex:test` | 4 / 62 testes, 0 falhas |
| `:app:lintDebug` | 0 erros, 53 avisos, 1 dica. Nenhum aviso em arquivo tocado (conferido em `app/build/reports/lint-results-debug.txt`) |
| `:app:assembleDebug`, `:app:assembleDebugAndroidTest`, `:app:assembleRelease` | BUILD SUCCESSFUL |
| Suíte instrumentada completa, rodada 1 (mesmo APK) | OK (66 testes), 191,6 s |
| Suíte instrumentada completa, rodada 2 (mesmo APK, logo em seguida) | OK (66 testes), 199,5 s |

Histórico honesto: a rodada com o APK de teste anterior à última correção deu **66 testes, 1 falha**: `AutonomyConversationTest.panelExplainsTheThreeLevelsTheChangeAndTheMissingProject` (texto "O padrão exige um projeto…" abaixo da dobra na região rolável). Corrigido com `performScrollTo()` antes de `assertIsDisplayed()`, sem enfraquecer a asserção. As duas rodadas acima são com o APK final. Antes desta rodada houve uma pilha de 60 testes com 7 falhas do meu próprio teste novo (seletor ambíguo e contagem acumulada), corrigidas no teste, não no produto.

## Correções da auditoria

Cada item: o que estava errado → onde está a correção → teste que cobre. Os testes foram escritos para o contrato novo (a API mudou, por isso **não foram rodados contra o código antigo**; não há prova de que falham no código anterior).

1. **Efeito rodava na thread do chamador (risco de ANR).** `EffectExecutor.execute` virou `suspend` (`EffectBarrier.kt:81`); a barreira executa em `scope.launch(dispatcher)` (`drive` `:332`, `runQueue` `:336`); `submit`/`approve`/`setMode` retornam sem esperar. Produção: `SessionStore.kt:121` com `Dispatchers.IO`. `CancellationException` não é engolida: o efeito vira Uncertain e a exceção é relançada (`:323`, `:347`). Testes: `EffectBarrierTest.effectRunsOnAnotherThreadAndSubmitReturnsWhileItIsStillHeld`, `cancellingTheScopeWhileAnEffectRunsMarksItUncertainAndNeverRepeatsIt`, `cancellationExceptionIsNotSwallowedByTheQueue`, `unknownResultOrExceptionBecomesUncertainWithoutAutomaticRepeat`, `noLockIsHeldWhileAnEffectRunsAndModeChangeDuringItAffectsTheNextEffect`.
2. **Aprovação não amarrada ao que é executado.** `ActionRequest` carrega `arguments` e `presentation` reais; o hash dos argumentos é calculado dentro dele (`AutonomyPolicy.kt:140`, sem parâmetro de hash fornecível); a impressão digital inclui a apresentação (`:146`). O executor recebe exatamente o request aprovado. Argumentos e apresentação ficam fora de `toString`, snapshot e log. Testes: `EffectBarrierTest.approvalOfAChangedPresentationOrArgumentsIsStaleAndNeverRuns`, `executorReceivesExactlyTheApprovedRequestWithItsArguments`, `argumentsAndPresentationStayOutOfEveryTextualView`.
3. **Mudança de revisão só era vista com `refreshIdentity`, que ninguém chamava.** `refreshIdentity` foi removido. O executor recebe a revisão esperada e faz comparação-e-troca dentro do efeito; `EffectResult.Stale` torna o efeito Invalidated sem efeito colateral. Contrato documentado na interface (`EffectBarrier.kt:59`, `Stale`; `:69`, regra; `:76`, `EffectExecutor`). Simulado: `SimulatedEffects.kt:28–30`. Testes: `SimulatedEffectsTest.revisionChangedAfterApprovalIsStaleAndDoesNothing`, `EffectBarrierTest.revisionChangedAfterApprovalMeansZeroEffects`.
4. **Pedido de aprovação sem apresentação mostrava "Ação sem descrição" com Aprovar habilitado.** Sem título, alvo, detalhe ou consequência não vazios, a política bloqueia com `BlockReason.PresentationIncomplete` (`AutonomyPolicy.kt:54`, checagem em `:198`). O caminho da UI foi removido: `ApprovalCard` retorna sem desenhar (`AutonomyComponents.kt:240`); `approval_unknown_action` removido dos dois arquivos de strings. Testes: `EffectBarrierTest.approvalWithoutCompletePresentationIsBlockedNeverAskedBlind`, `SessionAutonomyTest.approvalWithoutPresentationNeverShowsACardAndIsBlocked`, `AutonomyMatrixTest` (apresentação incompleta).
5. **Conta não checada no momento do efeito.** `AccountStanding` (Usable, Paused, Disconnected, ReauthRequired, Unavailable) é lido antes de cada efeito por `standingOf` (`SessionStore.kt:353`, só StateFlow, sob o lock da barreira; a ordem é barreira → loja). Cada motivo tem seu `BlockReason` (`AccountPaused`, `AccountDisconnected`, `AccountReauthRequired`, `AccountUnavailable`). Testes: `SessionAutonomyTest.pausedAndReauthAccountsCannotRunAnEffectAtExecutionTime`, `whileDisconnectedNewEffectsAreBlockedWithTheirOwnReason`, `EffectBarrierTest.accountStandingIsCheckedAtTheMomentOfExecution`, `eachAccountProblemHasItsOwnBlockReasonAndNothingRuns`.
6. **Desconectar fechava a barreira para sempre; reconectar fazia `submit` retornar null.** Desconectar chama `cancelPending()` (`SessionStore.kt:397`; `EffectBarrier.kt:286`), que cancela fila e pendentes sem fechar. Só excluir a conversa chama `close()` (`EffectBarrier.kt:289`). Reconectar não reativa itens cancelados. Testes: `SessionAutonomyTest.disconnectCancelsPendingEffectsButReconnectDoesNotReactivateThem`, `EffectBarrierTest.cancelPendingKeepsTheBarrierOpenSoReconnectingWorksAgain`, `closingCancelsTheQueueAndRefusesNewEffects`.
7. **Sem UI para estado de operações enviadas nem para cancelar (A4a.4).** `OperationCard` (`AutonomyComponents.kt:286`) mostra título, alvo, estado (Em execução / Cancelando / Incerta) e "Cancelar operação" só quando o executor suporta cancelar. Incerta diz que o resultado é desconhecido e que nada será repetido sozinho. Exposto reativamente em `ChatSession.operations` (`SessionStore.kt`); aparece na conversa (`AgentScreens.kt`) e no balão (`OverlayAgentTab.kt`). Testes: `AutonomyCardsTest.runningOperationOffersCancelOnlyWhenTheExecutorCanCancel`, `runningOperationWithoutCancelSupportHasNoCancelButton`, `uncertainOperationSaysNothingWillBeRepeatedAndOffersNoCancel`; `SessionAutonomyTest.runningAndUncertainOperationsAreExposedReactivelyWithCancelOnlyWhenSupported`.
8. **"Usar nesta sessão" abaixo da dobra e cortado no balão (design 07 mostra visível).** O painel tem área rolável (`AutonomyComponents.kt:147`: `weight(1f)` em tela cheia; `heightIn(max = scrollMaxHeight)` no balão) e o botão fica fixo na base (`TAG_USE_SESSION`, `:226`). Testes com fonte 1.3×: `AutonomyCardsTest.useInSessionStaysAtTheBottomOfTheFullScreenPanelWithLargeFont`, `useInSessionStaysAtTheBottomOfTheBubblePanelWithLargeFont`.
9. **`showAutonomy` não era chaveado pela sessão.** Agora `rememberSaveable(currentId)` (`OverlayAgentTab.kt:55`): trocar a conversa atual fecha o painel, como em `AgentScreens`. Teste: `AutonomyOverlayTest.panelOpenedInOneConversationDoesNotFollowToAnotherOne`.
10. **`requestedByUser` sem regra documentada.** KDoc em `AutonomyPolicy.kt:121–129` diz que só toque ou texto do usuário podem marcar `true`, nunca resposta da IA; padrão `false`. **Sem teste dedicado**: é contrato de documentação e de valor padrão. A matriz cobre os dois valores (`requested=true/false`).

## Capturas (abertas e comparadas com `docs/design/android/escuro/07.png`)

Todas em `capturas/`, todas abaixo de 500 KB.

- `A4a-autonomia-escuro.png` (217 KB) e `A4a-autonomia-claro.png` (220 KB) — **refeitas com o APK final**. "Autonomia da sessão" com os 3 níveis, Moderado selecionado, bloco "O que muda em relação a Supervisionado", nota de confirmação, e o botão "Usar nesta sessão" fixo na base, visível. Comparação com 07: mesma ordem e o mesmo botão na base. Diferenças: o texto "Modo atual" no nível Supervisionado; o cartão "O que muda" (não está no 07); a linha "Nenhuma ferramenta está disponível…"; a linha de preferência aparece cortada pela área de rolagem e diz "Usar como padrão de projeto" (no 07 diz "em Atlas", porque lá há projeto; em produção não há).
- `A4a-conversa-escuro.png` (126 KB) — **não refeita**. Mostra conversa com o chip "Supervisionado" e o painel fechado; as correções não mudaram o chip. Foi capturada antes do APK final.
- `A4a-balao-escuro.png` (468 KB) e `A4a-balao-autonomia-escuro.png` (442 KB) — **não refeitas e não usáveis como prova da correção**. São de antes da rodada final. Nesta sessão o balão não apareceu sobre as telas testadas (a janela `PromptLensBalao` existe, mas está com `mForceHideNonSystemOverlayWindow=true` e `mPolicyVisibility=false`, então o Android a oculta). Por isso o botão fixo no balão só foi provado por `AutonomyCardsTest`, não por captura.

## O que NÃO foi provado

- Nenhuma ferramenta real, projeto real ou conta real: a política só foi exercida com executor simulado. A ligação ao uso real é A8a/A9.
- Persistência: o snapshot/restauração da barreira é só em memória; a retomada após encerrar o processo de verdade (A4d) não foi testada.
- Operação real em "em execução"/"cancelando"/"incerta": o cartão foi exercitado com estado simulado.
- Balão na tela: não houve captura nova; a correção do botão no balão está coberta só pelo teste instrumentado.
- Os testes novos não foram rodados contra o código antigo (a API mudou); não há prova de que cada um falharia antes da correção.
- `requestedByUser` tem contrato documentado e padrão `false`, sem teste dedicado.
- Linha "Usar como padrão" ativa só foi exercitada com projeto criado pelo teste.
- TalkBack real não foi usado; há semântica de seleção (`selectable`, `RadioButton`) e descrição do chip, conferidas pelo snapshot de acessibilidade do `agent-device`.
- Estabilidade da correção do teste instável (`OverlayBubbleTest`): 2 execuções.
- Aparelho físico: NOT_RUN. Nenhuma ação foi feita no aparelho `RQCY10934YV`.
- Ajuste de ambiente: a permissão de sobreposição do app debug no emulador foi concedida por `adb -s emulator-5554 shell appops set` (não é interação de tela). O tema do emulador foi restaurado para claro ao final.

## Auditoria da supervisão (2026-12-16) — ACEITA

- Código relido após as correções: os 10 achados estão tratados.
- Rodada independente: build, lint e release OK; unitários 610 + 4 + 62, 0 falhas.
- Suíte instrumentada: a 1ª rodada teve 10 falhas de 66, todas no `OverlayBubbleTest`, com `UiAutomation Not connected`. Causa: a sessão do `agent-device` (`snapshothelper`) ficou aberta e segurava a única conexão de UiAutomation. Com a sessão fechada e os mesmos APKs: OK (66) duas vezes seguidas. Sempre rodar `agent-device close` antes da suíte.
- `mForceHideNonSystemOverlayWindow=true` foi observado com as Configurações do Android em primeiro plano: o sistema esconde sobreposições nessa tela. Não é defeito do balão.
- Pendente para A8a: limpar ou dispensar cartões de operação Incerta, que hoje ficam na conversa; impedir novo efeito entre o cancelamento da fila e o fim da desconexão da conta.
